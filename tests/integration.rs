use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, COOKIE, SET_COOKIE};
use axum::http::{HeaderValue, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use bytes::Bytes;
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tower::ServiceExt;

use ai_relay_gateway::background::spawn_background_services;
use ai_relay_gateway::build_router;
use ai_relay_gateway::config::AppConfig;
use ai_relay_gateway::crypto::{
    decrypt_secret, encrypt_secret, generate_gateway_key, hash_password, key_hint, sha256_hex,
};
use ai_relay_gateway::db::{
    backup_sqlite_to, cleanup_rolled_logs, export_config_bundle, import_from_legacy_sqlite,
    init_pool, restore_config_bundle, rollup_completed_days, rotate_encryption_key,
};
use ai_relay_gateway::state::AppState;

struct TestHarness {
    _dir: TempDir,
    state: AppState,
    app: Router,
    admin_password: String,
}

impl TestHarness {
    async fn new(allow_private_upstreams: bool) -> Self {
        let dir = TempDir::new().unwrap();
        let db_path = dir.path().join("test.db");
        let admin_password = "super-secure-admin-password".to_string();
        let pw_hash = hash_password(&admin_password).unwrap();
        let mut cfg =
            AppConfig::for_test(db_path, "test-encryption-key-material-32bytes!", pw_hash);
        cfg.allow_private_upstreams = allow_private_upstreams;
        let pool = init_pool(&cfg.database_path, 8).await.unwrap();
        let (state, log_rx) = AppState::new(cfg, pool).await.unwrap();
        let _workers = spawn_background_services(state.clone(), log_rx);
        let app = build_router(state.clone());
        Self {
            _dir: dir,
            state,
            app,
            admin_password,
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn add_provider(
        &self,
        name: &str,
        base_url: &str,
        formats: &[&str],
        strategy: &str,
        keys: &[&str],
        model_map: BTreeMap<&str, &str>,
        timeout_ms: i64,
        max_concurrency: i64,
    ) -> i64 {
        let res = sqlx::query(
            "INSERT INTO providers (name, base_url, formats, key_strategy, model_map, models, timeout_ms, max_concurrency, cb_failure_threshold, enabled)
             VALUES (?, ?, ?, ?, ?, '[\"gpt-4o\",\"claude-3-7-sonnet-20250219\"]', ?, ?, 0, 1)",
        )
        .bind(name)
        .bind(base_url)
        .bind(serde_json::to_string(formats).unwrap())
        .bind(strategy)
        .bind(serde_json::to_string(&model_map).unwrap())
        .bind(timeout_ms)
        .bind(max_concurrency)
        .execute(&self.state.db)
        .await
        .unwrap();
        let pid = res.last_insert_rowid();

        for (i, k) in keys.iter().enumerate() {
            let enc = encrypt_secret(k, self.state.config.encryption_key.as_str()).unwrap();
            sqlx::query(
                "INSERT INTO provider_keys (provider_id, alias, key_enc, key_hint, priority, max_concurrency)
                 VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(pid)
            .bind(format!("k{}", i + 1))
            .bind(enc)
            .bind(key_hint(k))
            .bind(i as i64)
            .bind(if max_concurrency > 0 { Some(max_concurrency) } else { None })
            .execute(&self.state.db)
            .await
            .unwrap();
        }
        for model in ["gpt-4o", "claude-3-7-sonnet-20250219"] {
            sqlx::query("INSERT OR IGNORE INTO model_prices (model, catalog_base) VALUES (?, ?)")
                .bind(model)
                .bind(json!({"input": 1_000_000, "output": 1_000_000}).to_string())
                .execute(&self.state.db)
                .await
                .unwrap();
        }
        self.state.reload_config().await.unwrap();
        pid
    }

    async fn add_model_price(&self, model: &str) {
        sqlx::query("INSERT OR REPLACE INTO model_prices (model, catalog_base) VALUES (?, ?)")
            .bind(model)
            .bind(json!({"input": 1_000_000, "output": 1_000_000}).to_string())
            .execute(&self.state.db)
            .await
            .unwrap();
        self.state.reload_config().await.unwrap();
    }

    async fn attach_to_default_route(&self, provider_ids: &[i64]) {
        let def_id: i64 = sqlx::query_scalar("SELECT id FROM routes WHERE is_default = 1 LIMIT 1")
            .fetch_one(&self.state.db)
            .await
            .unwrap();
        sqlx::query("DELETE FROM route_providers WHERE route_id = ?")
            .bind(def_id)
            .execute(&self.state.db)
            .await
            .unwrap();
        for (pos, pid) in provider_ids.iter().enumerate() {
            sqlx::query(
                "INSERT INTO route_providers (route_id, provider_id, position) VALUES (?, ?, ?)",
            )
            .bind(def_id)
            .bind(pid)
            .bind(pos as i64)
            .execute(&self.state.db)
            .await
            .unwrap();
        }
        self.state.reload_config().await.unwrap();
    }

    async fn add_route(
        &self,
        name: &str,
        patterns: &[&str],
        position: i64,
        provider_ids: &[i64],
    ) -> i64 {
        let res = sqlx::query(
            "INSERT INTO routes (name, model_patterns, is_default, position) VALUES (?, ?, 0, ?)",
        )
        .bind(name)
        .bind(serde_json::to_string(patterns).unwrap())
        .bind(position)
        .execute(&self.state.db)
        .await
        .unwrap();
        let rid = res.last_insert_rowid();
        for (pos, pid) in provider_ids.iter().enumerate() {
            sqlx::query(
                "INSERT INTO route_providers (route_id, provider_id, position) VALUES (?, ?, ?)",
            )
            .bind(rid)
            .bind(pid)
            .bind(pos as i64)
            .execute(&self.state.db)
            .await
            .unwrap();
        }
        self.state.reload_config().await.unwrap();
        rid
    }

    async fn add_gateway_key(&self, name: &str, route_id: Option<i64>) -> String {
        let raw = generate_gateway_key();
        sqlx::query(
            "INSERT INTO gateway_keys (name, key_hash, key_prefix, route_id, enabled) VALUES (?, ?, ?, ?, 1)",
        )
        .bind(name)
        .bind(sha256_hex(&raw))
        .bind(&raw[..12])
        .bind(route_id)
        .execute(&self.state.db)
        .await
        .unwrap();
        self.state.reload_config().await.unwrap();
        raw
    }
}

async fn spawn_mock_server(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn test_responses_accepts_body_above_previous_default_limit() {
    let h = TestHarness::new(true).await;
    let gateway_key = h.add_gateway_key("large-request", None).await;
    let mut request = br#"{"model":"large-request-test","input":""#.to_vec();
    request.resize(21 * 1024 * 1024 - 2, b'x');
    request.extend_from_slice(b"\"}");

    let response = h
        .app
        .oneshot(
            Request::post("/v1/responses")
                .header(AUTHORIZATION, format!("Bearer {gateway_key}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(request))
                .unwrap(),
        )
        .await
        .unwrap();

    // The gateway reads the body and extracts the model before checking for providers.
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    let error: Value = serde_json::from_slice(&body).unwrap();
    assert!(error["error"]["message"]
        .as_str()
        .unwrap()
        .contains("large-request-test"));
}

#[tokio::test]
async fn test_routing_precedence_and_unknown_field_preservation() {
    let h = TestHarness::new(true).await;

    let make_echo = |tag: &'static str| {
        Router::new().route(
            "/v1/{*rest}",
            post(move |body: Bytes| async move {
                let parsed: Value = serde_json::from_slice(&body).unwrap();
                Json(json!({
                    "id": "chatcmpl-test",
                    "provider_tag": tag,
                    "echo_model": parsed["model"],
                    "echo_reasoning": parsed["reasoning"],
                    "echo_custom": parsed["custom_nested"],
                    "choices": [{"message": {"role": "assistant", "content": "ok"}}],
                    "usage": {"prompt_tokens": 10, "completion_tokens": 5}
                }))
            }),
        )
    };

    let url_def = spawn_mock_server(make_echo("default-prov")).await;
    let url_claude = spawn_mock_server(make_echo("claude-prov")).await;
    let url_pinned = spawn_mock_server(make_echo("pinned-prov")).await;

    let p_def = h
        .add_provider(
            "def",
            &url_def,
            &["openai-chat", "anthropic"],
            "sequential",
            &["sk-def"],
            BTreeMap::new(),
            10_000,
            0,
        )
        .await;
    let p_claude = h
        .add_provider(
            "claude",
            &url_claude,
            &["openai-chat", "anthropic"],
            "sequential",
            &["sk-cl"],
            BTreeMap::from([("claude-3-7-*", "claude-3-7-sonnet-20250219")]),
            10_000,
            0,
        )
        .await;
    let p_pinned = h
        .add_provider(
            "pinned",
            &url_pinned,
            &["openai-chat", "anthropic"],
            "sequential",
            &["sk-pin"],
            BTreeMap::new(),
            10_000,
            0,
        )
        .await;

    h.attach_to_default_route(&[p_def]).await;
    h.add_route("claude-route", &["claude-*"], 10, &[p_claude])
        .await;
    let pinned_rid = h.add_route("vip-route", &[], 20, &[p_pinned]).await;

    let auto_gk = h.add_gateway_key("auto", None).await;
    let pinned_gk = h.add_gateway_key("vip", Some(pinned_rid)).await;

    // 1. Model pattern route + model mapping + unknown field preservation
    let payload = json!({
        "messages": [{"role": "user", "content": "Mention \"model\":\"fake\" inside text"}],
        "model": "claude-3-7-latest",
        "reasoning": {"effort": "high"},
        "custom_nested": {"keep_me": [1, 2, 3]}
    });
    let res = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/chat/completions")
                .header(AUTHORIZATION, format!("Bearer {auto_gk}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body: Value =
        serde_json::from_slice(&axum::body::to_bytes(res.into_body(), 65536).await.unwrap())
            .unwrap();
    assert_eq!(body["provider_tag"], "claude-prov");
    assert_eq!(body["echo_model"], "claude-3-7-sonnet-20250219");
    assert_eq!(body["echo_reasoning"]["effort"], "high");
    assert_eq!(body["echo_custom"]["keep_me"][2], 3);

    // 2. Pinned gateway key overrides model pattern route
    let res2 = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/chat/completions")
                .header(AUTHORIZATION, format!("Bearer {pinned_gk}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let body2: Value =
        serde_json::from_slice(&axum::body::to_bytes(res2.into_body(), 65536).await.unwrap())
            .unwrap();
    assert_eq!(body2["provider_tag"], "pinned-prov");

    // 3. Unmatched model falls back to default route
    let res3 = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/chat/completions")
                .header(AUTHORIZATION, format!("Bearer {auto_gk}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "gpt-4o", "messages": []}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let body3: Value =
        serde_json::from_slice(&axum::body::to_bytes(res3.into_body(), 65536).await.unwrap())
            .unwrap();
    assert_eq!(body3["provider_tag"], "default-prov");
}

#[tokio::test]
async fn test_gateway_key_model_mappings_select_provider_and_rewrite_model() {
    let h = TestHarness::new(true).await;
    let first_models = Arc::new(tokio::sync::Mutex::new(Vec::new()));
    let second_models = Arc::new(tokio::sync::Mutex::new(Vec::new()));

    let make_echo = |tag: &'static str, models: Arc<tokio::sync::Mutex<Vec<String>>>| {
        Router::new().route(
            "/v1/chat/completions",
            post(move |Json(body): Json<Value>| {
                let models = models.clone();
                async move {
                    models
                        .lock()
                        .await
                        .push(body["model"].as_str().unwrap_or_default().to_string());
                    Json(json!({
                        "provider_tag": tag,
                        "model": body["model"],
                        "usage": {"prompt_tokens": 1, "completion_tokens": 1}
                    }))
                }
            }),
        )
    };
    let first_url = spawn_mock_server(make_echo("first", first_models.clone())).await;
    let second_url = spawn_mock_server(make_echo("second", second_models.clone())).await;
    let first_provider = h
        .add_provider(
            "model-first",
            &first_url,
            &["openai-chat"],
            "sequential",
            &["sk-first"],
            BTreeMap::new(),
            10_000,
            0,
        )
        .await;
    let second_provider = h
        .add_provider(
            "model-second",
            &second_url,
            &["openai-chat"],
            "sequential",
            &["sk-second"],
            BTreeMap::new(),
            10_000,
            0,
        )
        .await;
    h.attach_to_default_route(&[first_provider]).await;
    h.add_model_price("gpt-6.1-sol").await;
    h.add_model_price("gpt-6.3-astra").await;
    let gateway_key = h.add_gateway_key("model-map", None).await;
    let model_map = json!({
        "gpt-6-luna": {"provider_id": first_provider, "model": "gpt-6.1-sol"},
        "gpt-6.2-sol": {"provider_id": first_provider, "model": "gpt-6.1-sol"},
        "gpt-6.3-astra": {"provider_id": second_provider, "model": "gpt-6.3-astra"},
        "gpt-6-legacy-*": {"provider_id": first_provider, "model": "gpt-6.1-sol"}
    });
    sqlx::query("UPDATE gateway_keys SET model_map = ? WHERE key_hash = ?")
        .bind(model_map.to_string())
        .bind(sha256_hex(&gateway_key))
        .execute(&h.state.db)
        .await
        .unwrap();
    h.state.reload_config().await.unwrap();

    for (client_model, expected_provider, expected_model) in [
        ("gpt-6-luna", "first", "gpt-6.1-sol"),
        ("gpt-6.2-sol", "first", "gpt-6.1-sol"),
        ("gpt-6.3-astra", "second", "gpt-6.3-astra"),
        ("gpt-6-legacy-preview", "first", "gpt-6.1-sol"),
    ] {
        let response = h
            .app
            .clone()
            .oneshot(
                Request::post("/v1/chat/completions")
                    .header(AUTHORIZATION, format!("Bearer {gateway_key}"))
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(json!({"model": client_model}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = serde_json::from_slice(
            &axum::body::to_bytes(response.into_body(), 65536)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(body["provider_tag"], expected_provider);
        assert_eq!(body["model"], expected_model);
    }

    assert_eq!(
        *first_models.lock().await,
        vec!["gpt-6.1-sol", "gpt-6.1-sol", "gpt-6.1-sol"]
    );
    assert_eq!(*second_models.lock().await, vec!["gpt-6.3-astra"]);

    let models = h
        .app
        .clone()
        .oneshot(
            Request::get("/v1/models")
                .header(AUTHORIZATION, format!("Bearer {gateway_key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(
        &axum::body::to_bytes(models.into_body(), 65536)
            .await
            .unwrap(),
    )
    .unwrap();
    let exposed: Vec<&str> = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|model| model["id"].as_str())
        .collect();
    assert!(exposed.contains(&"gpt-6-luna"));
    assert!(exposed.contains(&"gpt-6.3-astra"));

    let backup = export_config_bundle(&h.state.db).await.unwrap();
    assert_eq!(
        backup.gateway_keys[0].model_map["gpt-6.3-astra"].provider_name,
        "model-second"
    );
    restore_config_bundle(&h.state.db, &backup, true)
        .await
        .unwrap();
    h.state.reload_config().await.unwrap();
    let restored = h
        .state
        .runtime
        .config
        .load()
        .gateway_keys
        .get(&sha256_hex(&gateway_key))
        .unwrap()
        .model_map["gpt-6.3-astra"]
        .provider_id;
    assert_eq!(
        h.state.runtime.config.load().providers[&restored].name,
        "model-second"
    );
}

#[tokio::test]
async fn spend_cap_upgrade_counts_rolled_and_unrolled_charges_once() {
    let db = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql(include_str!("../migrations/0001_init.sql"))
        .execute(&db)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO gateway_keys (name, key_hash, key_prefix, enabled)
             VALUES ('one', 'a', 'a', 1), ('two', 'b', 'b', 0);
         INSERT INTO request_logs (ts, gateway_key_id, cost_nano_usd)
             VALUES (1, 1, 100), (2, 1, 20), (3, 1, NULL), (86400001, 1, 30), (4, 2, 7);",
    )
    .execute(&db)
    .await
    .unwrap();
    rollup_completed_days(&db, 86_400_000).await.unwrap();
    // One rolled row has expired, another is retained. A late log arrived
    // for the already rolled day, beyond the progress cursor.
    sqlx::raw_sql(
        "DELETE FROM request_logs WHERE id = 1;
         INSERT INTO request_logs (ts, gateway_key_id, cost_nano_usd) VALUES (5, 1, 4);",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../migrations/0008_gateway_key_spend_caps.sql"
    ))
    .execute(&db)
    .await
    .unwrap();
    let rows: Vec<(i64, Option<i64>, bool, Option<String>)> = sqlx::query_as(
        "SELECT spend_total_nano_usd, spend_limit_nano_usd, enabled, disabled_reason
         FROM gateway_keys ORDER BY id",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![
            (154, None, true, None),
            (7, None, false, Some("manual".into()))
        ]
    );

    // Migration 0009 unlocks uncapped keys stuck in unknown_cost while keeping
    // capped unknown_cost keys and manually disabled keys untouched.
    sqlx::raw_sql(
        "INSERT INTO gateway_keys (name, key_hash, key_prefix, spend_limit_nano_usd, enabled, disabled_reason)
             VALUES ('uncapped-stuck', 'c', 'c', NULL, 0, 'unknown_cost'),
                    ('capped-unknown', 'd', 'd', 500, 0, 'unknown_cost');",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../migrations/0009_unlock_uncapped_unknown_cost_keys.sql"
    ))
    .execute(&db)
    .await
    .unwrap();
    let migrated: Vec<(String, Option<i64>, bool, Option<String>)> = sqlx::query_as(
        "SELECT name, spend_limit_nano_usd, enabled, disabled_reason
         FROM gateway_keys ORDER BY id",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(
        migrated,
        vec![
            ("one".into(), None, true, None),
            ("two".into(), None, false, Some("manual".into())),
            ("uncapped-stuck".into(), None, true, None),
            (
                "capped-unknown".into(),
                Some(500),
                false,
                Some("unknown_cost".into())
            ),
        ]
    );
}

#[tokio::test]
async fn spend_cap_allows_in_flight_completion_across_restore() {
    let h = TestHarness::new(true).await;
    let started = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let (arrived, resume) = (started.clone(), release.clone());
    let upstream = Router::new().route(
        "/v1/chat/completions",
        post(move |Json(body): Json<Value>| {
            let (arrived, resume) = (arrived.clone(), resume.clone());
            async move {
                if body["wait"] == true {
                    arrived.notify_one();
                    resume.notified().await;
                }
                Json(json!({"choices": [], "usage":{"prompt_tokens":1, "completion_tokens":1}}))
            }
        }),
    );
    let url = spawn_mock_server(upstream).await;
    let pid = h
        .add_provider(
            "overlap",
            &url,
            &["openai-chat"],
            "sequential",
            &["sk-overlap"],
            BTreeMap::new(),
            10_000,
            0,
        )
        .await;
    h.attach_to_default_route(&[pid]).await;
    let key = h.add_gateway_key("limited", None).await;
    let other = h.add_gateway_key("other", None).await;
    let hash = sha256_hex(&key);
    sqlx::query("UPDATE gateway_keys SET spend_limit_nano_usd = 2000 WHERE key_hash = ?")
        .bind(&hash)
        .execute(&h.state.db)
        .await
        .unwrap();
    h.state.reload_config().await.unwrap();
    let backup = export_config_bundle(&h.state.db).await.unwrap();
    let send = |token: &str, wait: bool| {
        h.app.clone().oneshot(
            Request::post("/v1/chat/completions")
                .header(AUTHORIZATION, format!("Bearer {token}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model":"gpt-4o", "wait":wait}).to_string(),
                ))
                .unwrap(),
        )
    };
    let in_flight = tokio::spawn(send(&key, true));
    tokio::time::timeout(Duration::from_secs(5), started.notified())
        .await
        .unwrap();
    assert_eq!(send(&key, false).await.unwrap().status(), StatusCode::OK);
    assert_eq!(
        send(&key, false).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(send(&other, false).await.unwrap().status(), StatusCode::OK);

    // Restoring an older bundle must neither undo the crossing charge nor
    // change the identity held by the request that is still running.
    restore_config_bundle(&h.state.db, &backup, true)
        .await
        .unwrap();
    h.state.reload_config().await.unwrap();
    assert_eq!(
        send(&key, false).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    release.notify_one();
    assert_eq!(in_flight.await.unwrap().unwrap().status(), StatusCode::OK);
    let saved: (i64, i64, String) = sqlx::query_as(
        "SELECT spend_total_nano_usd, spend_limit_nano_usd, disabled_reason
         FROM gateway_keys WHERE key_hash = ?",
    )
    .bind(hash)
    .fetch_one(&h.state.db)
    .await
    .unwrap();
    assert_eq!(saved, (4000, 2000, "spend_limit".into()));
}

#[tokio::test]
async fn test_gateway_key_spend_cap_and_unknown_cost_locks() {
    let h = TestHarness::new(true).await;
    let upstream = Router::new().route(
        "/v1/chat/completions",
        post(|Json(body): Json<Value>| async move {
            let mut response = json!({
                "choices": [{"message": {"role": "assistant", "content": "ok"}}]
            });
            if body["model"] == "gpt-4o" {
                response["usage"] = json!({"prompt_tokens": 1000, "completion_tokens": 0});
            }
            Json(response)
        }),
    );
    let upstream_url = spawn_mock_server(upstream).await;
    let provider_id = h
        .add_provider(
            "spend-caps",
            &upstream_url,
            &["openai-chat"],
            "sequential",
            &["sk-spend"],
            BTreeMap::new(),
            10_000,
            0,
        )
        .await;
    h.attach_to_default_route(&[provider_id]).await;

    let capped_key = h.add_gateway_key("capped", None).await;
    let capped_id: i64 = sqlx::query_scalar("SELECT id FROM gateway_keys WHERE key_hash = ?")
        .bind(sha256_hex(&capped_key))
        .fetch_one(&h.state.db)
        .await
        .unwrap();
    sqlx::query("UPDATE gateway_keys SET spend_limit_nano_usd = 500000 WHERE id = ?")
        .bind(capped_id)
        .execute(&h.state.db)
        .await
        .unwrap();
    h.state.reload_config().await.unwrap();

    let send = |key: String, model: &'static str| {
        h.app.clone().oneshot(
            Request::post("/v1/chat/completions")
                .header(AUTHORIZATION, format!("Bearer {key}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"model": model}).to_string()))
                .unwrap(),
        )
    };
    let snapshot = h.state.runtime.config.load_full();
    let priced = send(capped_key.clone(), "gpt-4o").await.unwrap();
    assert_eq!(priced.status(), StatusCode::OK);
    assert!(
        Arc::ptr_eq(&snapshot, &h.state.runtime.config.load_full()),
        "a charge must not replace the routing and pricing snapshot"
    );
    let stopped = snapshot.gateway_keys.get(&sha256_hex(&capped_key)).unwrap();
    assert_eq!(stopped.spend_total_nano_usd, 1_000_000);
    assert_eq!(stopped.disabled_reason.as_deref(), Some("spend_limit"));
    let blocked = send(capped_key, "gpt-4o").await.unwrap();
    assert_eq!(blocked.status(), StatusCode::FORBIDDEN);
    let blocked_body: Value = serde_json::from_slice(
        &axum::body::to_bytes(blocked.into_body(), 4096)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(blocked_body["error"]["code"], "spending_limit_reached");
    let (enabled, total, reason): (i64, i64, String) = sqlx::query_as(
        "SELECT enabled, spend_total_nano_usd, disabled_reason FROM gateway_keys WHERE id = ?",
    )
    .bind(capped_id)
    .fetch_one(&h.state.db)
    .await
    .unwrap();
    assert_eq!(enabled, 0);
    assert_eq!(total, 1_000_000);
    assert_eq!(reason, "spend_limit");

    // An uncapped key is never locked on unknown cost.
    let uncapped_unknown_key = h.add_gateway_key("uncapped-unknown-cost", None).await;
    let first_uncapped = send(uncapped_unknown_key.clone(), "unpriced-model")
        .await
        .unwrap();
    assert_eq!(first_uncapped.status(), StatusCode::OK);
    let second_uncapped = send(uncapped_unknown_key.clone(), "unpriced-model")
        .await
        .unwrap();
    assert_eq!(second_uncapped.status(), StatusCode::OK);
    let uncapped_state = h
        .state
        .runtime
        .config
        .load()
        .gateway_keys
        .get(&sha256_hex(&uncapped_unknown_key))
        .unwrap();
    assert!(uncapped_state.enabled);
    assert_eq!(uncapped_state.disabled_reason, None);

    // A capped key locks on a completed 2xx response with unresolvable cost.
    let unknown_key = h.add_gateway_key("capped-unknown-cost", None).await;
    sqlx::query("UPDATE gateway_keys SET spend_limit_nano_usd = 500000 WHERE key_hash = ?")
        .bind(sha256_hex(&unknown_key))
        .execute(&h.state.db)
        .await
        .unwrap();
    h.state.reload_config().await.unwrap();
    let unknown_response = send(unknown_key.clone(), "unpriced-model").await.unwrap();
    assert_eq!(unknown_response.status(), StatusCode::OK);
    let unknown_blocked = send(unknown_key, "unpriced-model").await.unwrap();
    assert_eq!(unknown_blocked.status(), StatusCode::FORBIDDEN);
    let unknown_body: Value = serde_json::from_slice(
        &axum::body::to_bytes(unknown_blocked.into_body(), 4096)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(unknown_body["error"]["code"], "spend_unknown");
}

#[tokio::test]
async fn test_priced_failover_and_completed_stream_disconnect_do_not_lock_capped_key() {
    let h = TestHarness::new(true).await;
    h.add_model_price("gpt-6.3-astra").await;

    let chat_hits = Arc::new(AtomicUsize::new(0));
    let chat_hits_upstream = Arc::clone(&chat_hits);
    let responses_hits = Arc::new(AtomicUsize::new(0));
    let responses_hits_upstream = Arc::clone(&responses_hits);
    let pre_header_started = Arc::new(tokio::sync::Notify::new());
    let pre_header_started_upstream = Arc::clone(&pre_header_started);

    let upstream = Router::new()
        .route(
            "/v1/chat/completions",
            post(move |Json(body): Json<Value>| {
                let hits = Arc::clone(&chat_hits_upstream);
                let started = Arc::clone(&pre_header_started_upstream);
                async move {
                    if body["mode"] == "all_fail" {
                        return (StatusCode::BAD_GATEWAY, "provider outage").into_response();
                    }
                    if body["mode"] == "stall_before_headers" {
                        started.notify_one();
                        tokio::time::sleep(Duration::from_secs(30)).await;
                        return StatusCode::OK.into_response();
                    }
                    if hits.fetch_add(1, Ordering::SeqCst) == 0 {
                        (StatusCode::BAD_GATEWAY, "upstream timed out after dispatch")
                            .into_response()
                    } else {
                        Json(json!({
                            "choices": [{"message": {"role": "assistant", "content": "ok"}}],
                            "usage": {"prompt_tokens": 1, "completion_tokens": 1}
                        }))
                        .into_response()
                    }
                }
            }),
        )
        .route(
            "/v1/responses",
            post(move || {
                let hits = Arc::clone(&responses_hits_upstream);
                async move {
                    let hit = hits.fetch_add(1, Ordering::SeqCst);
                    if hit == 0 {
                        return (StatusCode::BAD_GATEWAY, "temporary upstream 502")
                            .into_response();
                    }
                    // Emit response.completed with final usage and then hold the socket open
                    // so the client closes after reading response.completed.
                    let stream = async_stream::stream! {
                        yield Ok::<Bytes, std::io::Error>(Bytes::from_static(
                            b"event: response.created\ndata: {\"type\":\"response.created\"}\n\n",
                        ));
                        yield Ok(Bytes::from_static(
                            b"event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":10,\"output_tokens\":5}}}\n\n",
                        ));
                        if hit == 1 {
                            tokio::time::sleep(Duration::from_secs(30)).await;
                        }
                    };
                    Response::builder()
                        .status(200)
                        .header(CONTENT_TYPE, "text/event-stream")
                        .body(Body::from_stream(stream))
                        .unwrap()
                }
            }),
        );
    let upstream_url = spawn_mock_server(upstream).await;
    let provider_id = h
        .add_provider(
            "priced-failover-spend",
            &upstream_url,
            &["openai-chat", "openai-responses"],
            "sequential",
            &["sk-retry-spend"],
            BTreeMap::new(),
            10_000,
            0,
        )
        .await;
    h.attach_to_default_route(&[provider_id]).await;

    let gateway_key = h.add_gateway_key("capped-failover", None).await;
    let key_id: i64 = sqlx::query_scalar("SELECT id FROM gateway_keys WHERE key_hash = ?")
        .bind(sha256_hex(&gateway_key))
        .fetch_one(&h.state.db)
        .await
        .unwrap();
    sqlx::query("UPDATE gateway_keys SET spend_limit_nano_usd = 1000000 WHERE id = ?")
        .bind(key_id)
        .execute(&h.state.db)
        .await
        .unwrap();
    h.state.reload_config().await.unwrap();

    // 1. Failover after a 502 that succeeds with known cost charges spend and keeps the key enabled.
    let res = h
        .app
        .clone()
        .oneshot(
            Request::post("/v1/chat/completions")
                .header(AUTHORIZATION, format!("Bearer {gateway_key}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"model": "gpt-4o"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let (enabled, total, reason): (i64, i64, Option<String>) = sqlx::query_as(
        "SELECT enabled, spend_total_nano_usd, disabled_reason FROM gateway_keys WHERE id = ?",
    )
    .bind(key_id)
    .fetch_one(&h.state.db)
    .await
    .unwrap();
    assert_eq!(enabled, 1);
    assert_eq!(total, 2_000);
    assert_eq!(reason, None);

    // 2. Streaming /v1/responses failover after 502 where client disconnects right after receiving
    //    response.completed still records the exact cost and keeps the capped key enabled.
    let sse_res = h
        .app
        .clone()
        .oneshot(
            Request::post("/v1/responses")
                .header(AUTHORIZATION, format!("Bearer {gateway_key}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "gpt-6.3-astra", "input": "hi", "stream": true}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sse_res.status(), StatusCode::OK);
    let mut sse_body = sse_res.into_body().into_data_stream();
    let mut seen = String::new();
    while let Some(chunk) = futures_util::StreamExt::next(&mut sse_body).await {
        seen.push_str(std::str::from_utf8(&chunk.unwrap()).unwrap());
        if seen.contains("response.completed") {
            break;
        }
    }
    drop(sse_body);
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let total: i64 =
                sqlx::query_scalar("SELECT spend_total_nano_usd FROM gateway_keys WHERE id = ?")
                    .bind(key_id)
                    .fetch_one(&h.state.db)
                    .await
                    .unwrap();
            if total == 17_000 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("completed stream usage should be persisted");
    let (enabled, total, reason): (i64, i64, Option<String>) = sqlx::query_as(
        "SELECT enabled, spend_total_nano_usd, disabled_reason FROM gateway_keys WHERE id = ?",
    )
    .bind(key_id)
    .fetch_one(&h.state.db)
    .await
    .unwrap();
    assert_eq!(enabled, 1);
    assert_eq!(total, 17_000);
    assert_eq!(reason, None);

    // 3. Subsequent request on the same capped key is accepted.
    let follow_up = h
        .app
        .clone()
        .oneshot(
            Request::post("/v1/responses")
                .header(AUTHORIZATION, format!("Bearer {gateway_key}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "gpt-6.3-astra", "input": "next", "stream": true}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(follow_up.status(), StatusCode::OK);
    let _ = axum::body::to_bytes(follow_up.into_body(), 4096)
        .await
        .unwrap();

    // 4. An upstream 502 outage where all attempts fail does not lock the capped key.
    let outage = h
        .app
        .clone()
        .oneshot(
            Request::post("/v1/chat/completions")
                .header(AUTHORIZATION, format!("Bearer {gateway_key}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "gpt-4o", "mode": "all_fail"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(outage.status(), StatusCode::BAD_GATEWAY);

    // 5. Client cancellation before receiving response headers does not lock the capped key.
    let cancelled_req = tokio::spawn(
        h.app.clone().oneshot(
            Request::post("/v1/chat/completions")
                .header(AUTHORIZATION, format!("Bearer {gateway_key}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "gpt-4o", "mode": "stall_before_headers"}).to_string(),
                ))
                .unwrap(),
        ),
    );
    tokio::time::timeout(Duration::from_secs(2), pre_header_started.notified())
        .await
        .unwrap();
    cancelled_req.abort();
    let _ = cancelled_req.await;
    tokio::time::sleep(Duration::from_millis(50)).await;

    let still_ok = h
        .app
        .clone()
        .oneshot(
            Request::post("/v1/chat/completions")
                .header(AUTHORIZATION, format!("Bearer {gateway_key}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"model": "gpt-4o"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(still_ok.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_image_generation_and_multipart_edit_forwarding() {
    let h = TestHarness::new(true).await;
    let captured = Arc::new(tokio::sync::Mutex::new(Vec::<(String, Vec<u8>)>::new()));
    let captured_upstream = captured.clone();
    let upstream = Router::new().route(
        "/v1/{*rest}",
        post(move |req: Request<Body>| {
            let captured = captured_upstream.clone();
            async move {
                let path = req.uri().path().to_string();
                let body = axum::body::to_bytes(req.into_body(), 1_000_000)
                    .await
                    .unwrap()
                    .to_vec();
                captured.lock().await.push((path, body));
                Json(json!({"data": [{"url": "https://images.example/result.png"}]}))
            }
        }),
    );
    let upstream_url = spawn_mock_server(upstream).await;
    let provider_id = h
        .add_provider(
            "images",
            &upstream_url,
            &["openai-image-generation", "openai-image-edit"],
            "sequential",
            &["sk-image"],
            BTreeMap::from([
                ("image-client", "image-upstream"),
                ("edit-client", "edit-upstream"),
            ]),
            10_000,
            0,
        )
        .await;
    h.attach_to_default_route(&[provider_id]).await;
    let gateway_key = h.add_gateway_key("images", None).await;

    let generated = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/images/generations")
                .header(AUTHORIZATION, format!("Bearer {gateway_key}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model":"image-client","prompt":"a tree"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(generated.status(), StatusCode::OK);
    let generated_response: Value = serde_json::from_slice(
        &axum::body::to_bytes(generated.into_body(), 65536)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        generated_response["data"][0]["url"],
        "https://images.example/result.png"
    );

    let boundary = "image-boundary";
    let multipart = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"source.png\"\r\nContent-Type: image/png\r\n\r\nPNGDATA\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"prompt\"\r\n\r\nmake it blue\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nedit-client\r\n--{boundary}--\r\n"
    );
    let edited = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/images/edits")
                .header(AUTHORIZATION, format!("Bearer {gateway_key}"))
                .header(
                    CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(multipart))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(edited.status(), StatusCode::OK);

    let calls = captured.lock().await;
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "/v1/images/generations");
    let generation: Value = serde_json::from_slice(&calls[0].1).unwrap();
    assert_eq!(generation["model"], "image-upstream");
    assert_eq!(calls[1].0, "/v1/images/edits");
    let edit_body = String::from_utf8_lossy(&calls[1].1);
    assert!(edit_body.contains("PNGDATA"));
    assert!(edit_body.contains("make it blue"));
    assert!(edit_body.contains("edit-upstream"));
}

#[tokio::test]
async fn test_key_rotation_failover_and_client_error_no_retry() {
    let h = TestHarness::new(true).await;
    let p1_hits = Arc::new(AtomicUsize::new(0));
    let p1_hits_clone = Arc::clone(&p1_hits);

    let p1_router = Router::new().route(
        "/v1/chat/completions",
        post(move |headers: axum::http::HeaderMap| {
            let hits = Arc::clone(&p1_hits_clone);
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                let auth = headers
                    .get(AUTHORIZATION)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                if auth.contains("sk-exhausted") {
                    (
                        StatusCode::PAYMENT_REQUIRED,
                        Json(json!({"error": {"message": "insufficient_quota"}})),
                    )
                        .into_response()
                } else if auth.contains("sk-ratelimit") {
                    let mut res = (
                        StatusCode::TOO_MANY_REQUESTS,
                        Json(json!({"error": {"message": "slow down"}})),
                    )
                        .into_response();
                    res.headers_mut()
                        .insert("retry-after", HeaderValue::from_static("120"));
                    res
                } else if auth.contains("sk-badreq") {
                    (
                        StatusCode::BAD_REQUEST,
                        Json(json!({"error": {"message": "invalid temperature value"}})),
                    )
                        .into_response()
                } else {
                    (StatusCode::INTERNAL_SERVER_ERROR, "boom").into_response()
                }
            }
        }),
    );

    let p2_router = Router::new().route(
        "/v1/chat/completions",
        post(|| async {
            Json(json!({
                "id": "ok-from-p2",
                "choices": [{"message": {"content": "hello"}}],
                "usage": {"prompt_tokens": 5, "completion_tokens": 3}
            }))
        }),
    );

    let url1 = spawn_mock_server(p1_router).await;
    let url2 = spawn_mock_server(p2_router).await;

    let p1 = h
        .add_provider(
            "p1",
            &url1,
            &["openai-chat"],
            "sequential",
            &["sk-exhausted", "sk-ratelimit"],
            BTreeMap::new(),
            5_000,
            0,
        )
        .await;
    let p2 = h
        .add_provider(
            "p2",
            &url2,
            &["openai-chat"],
            "sequential",
            &["sk-good"],
            BTreeMap::new(),
            5_000,
            0,
        )
        .await;
    h.attach_to_default_route(&[p1, p2]).await;

    let gk = h.add_gateway_key("k1", None).await;
    let res = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/chat/completions")
                .header(AUTHORIZATION, format!("Bearer {gk}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "gpt-4o", "messages": []}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers().get("x-gateway-provider").unwrap(), "p2");
    assert_eq!(res.headers().get("x-gateway-attempts").unwrap(), "3");
    assert_eq!(p1_hits.load(Ordering::SeqCst), 2);

    // Wait briefly for async key patch persistence
    tokio::time::sleep(Duration::from_millis(150)).await;
    let statuses: Vec<String> = sqlx::query_scalar(
        "SELECT status FROM provider_keys WHERE provider_id = ? ORDER BY priority",
    )
    .bind(p1)
    .fetch_all(&h.state.db)
    .await
    .unwrap();
    assert_eq!(statuses, vec!["exhausted", "active"]);

    // Now test that CLIENT_ERROR (400) is NEVER retried
    let p_bad = h
        .add_provider(
            "p-bad",
            &url1,
            &["openai-chat"],
            "sequential",
            &["sk-badreq", "sk-unused"],
            BTreeMap::new(),
            5_000,
            0,
        )
        .await;
    h.attach_to_default_route(&[p_bad, p2]).await;
    let res_bad = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/chat/completions")
                .header(AUTHORIZATION, format!("Bearer {gk}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "gpt-4o", "messages": []}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_bad.status(), StatusCode::BAD_REQUEST);
    assert_eq!(res_bad.headers().get("x-gateway-attempts").unwrap(), "1");
    let after_rejection = h
        .state
        .runtime
        .config
        .load()
        .gateway_keys
        .get(&sha256_hex(&gk))
        .unwrap();
    assert!(after_rejection.enabled);
    assert_eq!(after_rejection.spend_total_nano_usd, 8_000);
}

#[tokio::test]
async fn test_pending_queue_retries_without_putting_the_key_on_cooldown() {
    let h = TestHarness::new(true).await;
    let hits = Arc::new(AtomicUsize::new(0));
    let server_hits = hits.clone();
    let url = spawn_mock_server(Router::new().route(
        "/v1/responses",
        post(move || {
            let hits = server_hits.clone();
            async move {
                let (message, retry_after) = match hits.fetch_add(1, Ordering::SeqCst) {
                    2 | 6 | 8 | 10 => {
                        return (
                            [(CONTENT_TYPE, "text/event-stream")],
                            "event: response.created\ndata: {\"type\":\"response.created\"}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":1,\"output_tokens\":1}}}\n\n",
                        )
                            .into_response();
                    }
                    7 => ("Too many pending requests, please retry later", Some("120")),
                    9 => ("Requests per minute exceeded", Some("120")),
                    0 => ("Too many pending requests, please retry later", Some("1")),
                    _ => ("Too many pending requests, please retry later", None),
                };
                let mut res = (
                    StatusCode::TOO_MANY_REQUESTS,
                    Json(json!({"error": {"message": message}})),
                )
                    .into_response();
                if let Some(seconds) = retry_after {
                    res.headers_mut()
                        .insert("retry-after", HeaderValue::from_static(seconds));
                }
                res
            }
        }),
    ))
    .await;
    let pid = h
        .add_provider(
            "queue",
            &url,
            &["openai-responses"],
            "sequential",
            &["sk-test"],
            BTreeMap::new(),
            5_000,
            0,
        )
        .await;
    h.attach_to_default_route(&[pid]).await;
    let key = h.state.runtime.config.load().keys_by_provider[&pid][0].clone();
    let gateway_key = h.add_gateway_key("queue-test", None).await;
    let send = || {
        h.app.clone().oneshot(
            Request::post("/v1/responses")
                .header(AUTHORIZATION, format!("Bearer {gateway_key}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"model":"gpt-4o","input":"test","stream":true}"#,
                ))
                .unwrap(),
        )
    };

    let started = std::time::Instant::now();
    let res = send().await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()["x-gateway-attempts"], "3");
    assert!(started.elapsed() >= Duration::from_secs(1));
    let body = axum::body::to_bytes(res.into_body(), 1_024).await.unwrap();
    assert!(std::str::from_utf8(&body)
        .unwrap()
        .contains("response.created"));

    let res = send().await.unwrap();
    assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(res.headers()["x-gateway-attempts"], "3");
    assert!(!res.headers().contains_key("retry-after"));
    assert_eq!(
        h.state.runtime.key_runtime(&key).health().status,
        ai_relay_gateway::db::models::KeyStatus::Active
    );
    let resumed = send().await.unwrap();
    assert_eq!(resumed.status(), StatusCode::OK);
    assert_eq!(resumed.headers()["x-gateway-attempts"], "1");
    drop(resumed);

    let res = send().await.unwrap();
    assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(res.headers()["x-gateway-attempts"], "1");
    assert_eq!(res.headers()["retry-after"], "120");
    assert_eq!(send().await.unwrap().status(), StatusCode::OK);

    let res = send().await.unwrap();
    assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(res.headers()["retry-after"], "120");
    let health = h.state.runtime.key_runtime(&key).health();
    assert_eq!(
        health.status,
        ai_relay_gateway::db::models::KeyStatus::Active
    );
    assert_eq!(health.cooldown_until, None);
    let next = send().await.unwrap();
    assert_eq!(next.status(), StatusCode::OK);
    assert_eq!(next.headers()["x-gateway-attempts"], "1");
    assert_eq!(hits.load(Ordering::SeqCst), 11);
}

#[tokio::test]
async fn test_keep_retrying_pending_requests_setting_and_deadline() {
    let h = TestHarness::new(true).await;

    let login = h
        .app
        .clone()
        .oneshot(
            Request::post("/api/admin/login")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "password": h.admin_password }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login.status(), StatusCode::OK);
    let cookie = login
        .headers()
        .get(SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let login_body: Value = serde_json::from_slice(
        &axum::body::to_bytes(login.into_body(), 8_192)
            .await
            .unwrap(),
    )
    .unwrap();
    let csrf = login_body["csrf_token"].as_str().unwrap().to_string();

    let get_settings = h
        .app
        .clone()
        .oneshot(
            Request::get("/api/admin/settings")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_settings.status(), StatusCode::OK);
    let initial_settings: Value = serde_json::from_slice(
        &axum::body::to_bytes(get_settings.into_body(), 8_192)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        initial_settings["keep_retrying_pending_requests"],
        json!(false)
    );

    let put_settings = h
        .app
        .clone()
        .oneshot(
            Request::put("/api/admin/settings")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "keep_retrying_pending_requests": true,
                        "max_attempts": 2,
                        "request_timeout_ms": 15_000
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(put_settings.status(), StatusCode::OK);
    assert!(
        h.state
            .runtime
            .config
            .load()
            .settings
            .keep_retrying_pending_requests
    );

    let hits = Arc::new(AtomicUsize::new(0));
    let server_hits = hits.clone();
    let url = spawn_mock_server(Router::new().route(
        "/v1/responses",
        post(move || {
            let hits = server_hits.clone();
            async move {
                let hit = hits.fetch_add(1, Ordering::SeqCst);
                if hit == 4 || hit >= 100 {
                    return (
                        [(CONTENT_TYPE, "text/event-stream")],
                        "event: response.created\ndata: {\"type\":\"response.created\"}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":1,\"output_tokens\":1}}}\n\n",
                    )
                        .into_response();
                }
                let mut res = (
                    StatusCode::TOO_MANY_REQUESTS,
                    Json(json!({"error": {"message": "Too many pending requests, please retry later"}})),
                )
                    .into_response();
                if hit == 5 {
                    res.headers_mut()
                        .insert("retry-after", HeaderValue::from_static("120"));
                }
                res
            }
        }),
    ))
    .await;

    let pid = h
        .add_provider(
            "queue-unlimited",
            &url,
            &["openai-responses"],
            "sequential",
            &["sk-test"],
            BTreeMap::new(),
            5_000,
            0,
        )
        .await;
    h.attach_to_default_route(&[pid]).await;
    let key = h.state.runtime.config.load().keys_by_provider[&pid][0].clone();
    let gateway_key = h.add_gateway_key("queue-unlimited-test", None).await;
    let send = || {
        h.app.clone().oneshot(
            Request::post("/v1/responses")
                .header(AUTHORIZATION, format!("Bearer {gateway_key}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"model":"gpt-4o","input":"test","stream":true}"#,
                ))
                .unwrap(),
        )
    };

    // Succeeds on attempt 5 (exceeding both max_attempts=2 and default 2 queue retries).
    let res = send().await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()["x-gateway-attempts"], "5");
    assert_eq!(
        h.state.runtime.key_runtime(&key).health().status,
        ai_relay_gateway::db::models::KeyStatus::Active
    );
    let body = axum::body::to_bytes(res.into_body(), 1_024).await.unwrap();
    assert!(std::str::from_utf8(&body)
        .unwrap()
        .contains("response.created"));

    // Retry-After exceeding the remaining deadline returns immediately without cooling down the key.
    let started = std::time::Instant::now();
    let res = send().await.unwrap();
    assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(res.headers()["x-gateway-attempts"], "1");
    assert_eq!(res.headers()["retry-after"], "120");
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(
        h.state.runtime.key_runtime(&key).health().status,
        ai_relay_gateway::db::models::KeyStatus::Active
    );

    // Lower deadline to 6s and verify retries keep going past 3 attempts until the deadline bounds them.
    let put_deadline = h
        .app
        .clone()
        .oneshot(
            Request::put("/api/admin/settings")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "request_timeout_ms": 6_000 }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(put_deadline.status(), StatusCode::OK);

    let res = send().await.unwrap();
    assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
    let deadline_attempts: usize = res.headers()["x-gateway-attempts"]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(deadline_attempts >= 4);
    assert_eq!(
        h.state.runtime.key_runtime(&key).health().status,
        ai_relay_gateway::db::models::KeyStatus::Active
    );

    // Key stayed active so the next request succeeds immediately once upstream admits it.
    hits.store(100, Ordering::SeqCst);
    let resumed = send().await.unwrap();
    assert_eq!(resumed.status(), StatusCode::OK);
    assert_eq!(resumed.headers()["x-gateway-attempts"], "1");
}

#[tokio::test]
async fn test_sse_peek_failover_fragmented_utf8_and_disconnect_cancellation() {
    let h = TestHarness::new(true).await;

    // Provider 1 returns HTTP 200 SSE with embedded error event
    let p1_router = Router::new().route(
        "/v1/messages",
        post(|| async {
            let body = "event: error\ndata: {\"error\":{\"message\":\"您的额度不足\"}}\n\n";
            Response::builder()
                .status(200)
                .header(CONTENT_TYPE, "text/event-stream")
                .body(Body::from(body))
                .unwrap()
        }),
    );

    // Provider 2 streams valid fragmented UTF-8 SSE chunks with Anthropic usage
    let p2_router = Router::new().route(
        "/v1/messages",
        post(|| async {
            let chunks: Vec<Result<Bytes, std::io::Error>> = vec![
                Ok(Bytes::from_static(b": keepalive\n\n")),
                Ok(Bytes::from_static(
                    b"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":42}}}\n\n",
                )),
                // Split multi-byte UTF-8 "你好" across chunks
                Ok(Bytes::copy_from_slice(&b"event: content_block_delta\ndata: {\"delta\":{\"text\":\""[..])),
                Ok(Bytes::copy_from_slice(&"你好".as_bytes()[..2])),
                Ok(Bytes::copy_from_slice(&"你好".as_bytes()[2..])),
                Ok(Bytes::from_static(b"\"}}\n\n")),
                Ok(Bytes::from_static(
                    b"event: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":17}}\n\n",
                )),
            ];
            Response::builder()
                .status(200)
                .header(CONTENT_TYPE, "text/event-stream")
                .body(Body::from_stream(futures_util::stream::iter(chunks)))
                .unwrap()
        }),
    );

    let url1 = spawn_mock_server(p1_router).await;
    let url2 = spawn_mock_server(p2_router).await;

    let p1 = h
        .add_provider(
            "sse-err",
            &url1,
            &["anthropic"],
            "sequential",
            &["sk-1"],
            BTreeMap::new(),
            5_000,
            0,
        )
        .await;
    let p2 = h
        .add_provider(
            "sse-ok",
            &url2,
            &["anthropic"],
            "sequential",
            &["sk-2"],
            BTreeMap::new(),
            5_000,
            0,
        )
        .await;
    h.attach_to_default_route(&[p1, p2]).await;

    let gk = h.add_gateway_key("claude-code", None).await;
    let res = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/messages")
                .header("x-api-key", &gk)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "claude-3-7-sonnet-20250219", "stream": true, "messages": []})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers().get("x-gateway-provider").unwrap(), "sse-ok");
    assert_eq!(res.headers().get("x-accel-buffering").unwrap(), "no");
    let raw = axum::body::to_bytes(res.into_body(), 65536).await.unwrap();
    let text = String::from_utf8(raw.to_vec()).unwrap();
    assert!(text.contains("你好"));

    // Wait for batched log writer flush
    tokio::time::sleep(Duration::from_millis(250)).await;
    let (in_tok, out_tok, failovers): (Option<i64>, Option<i64>, i64) = sqlx::query_as(
        "SELECT input_tokens, output_tokens, failovers FROM request_logs ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&h.state.db)
    .await
    .unwrap();
    assert_eq!(in_tok, Some(42));
    assert_eq!(out_tok, Some(17));
    assert_eq!(failovers, 1);

    // Test client disconnect cancels slow upstream and releases concurrency permit
    let cancelled = Arc::new(AtomicUsize::new(0));
    let cancelled_clone = Arc::clone(&cancelled);
    let slow_router = Router::new().route(
        "/v1/messages",
        post(move || {
            let flag = Arc::clone(&cancelled_clone);
            async move {
                struct DropGuard(Arc<AtomicUsize>);
                impl Drop for DropGuard {
                    fn drop(&mut self) {
                        self.0.fetch_add(1, Ordering::SeqCst);
                    }
                }
                let s = async_stream::stream! {
                    let _guard = DropGuard(flag);
                    yield Ok::<Bytes, std::io::Error>(Bytes::from_static(b"data: {\"hello\":1}\n\n"));
                    tokio::time::sleep(Duration::from_secs(30)).await;
                    yield Ok(Bytes::from_static(b"data: {\"chunk\":1}\n\n"));
                };
                Response::builder()
                    .status(200)
                    .header(CONTENT_TYPE, "text/event-stream")
                    .body(Body::from_stream(s))
                    .unwrap()
            }
        }),
    );
    let url_slow = spawn_mock_server(slow_router).await;
    let p_slow = h
        .add_provider(
            "slow",
            &url_slow,
            &["anthropic"],
            "sequential",
            &["sk-slow"],
            BTreeMap::new(),
            5_000,
            1,
        )
        .await;
    h.attach_to_default_route(&[p_slow]).await;
    let slow_gateway_key_id: i64 =
        sqlx::query_scalar("SELECT id FROM gateway_keys WHERE key_hash = ?")
            .bind(sha256_hex(&gk))
            .fetch_one(&h.state.db)
            .await
            .unwrap();

    let slow_keys = h
        .state
        .runtime
        .config
        .load()
        .keys_by_provider
        .get(&p_slow)
        .unwrap()
        .clone();
    let rt = h.state.runtime.key_runtime(&slow_keys[0]);

    // 1. Mid-stream disconnect on an uncapped key cancels upstream, releases permit, and keeps key enabled.
    let res_slow = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/messages")
                .header("x-api-key", &gk)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "claude-3-7-sonnet-20250219", "stream": true}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_slow.status(), StatusCode::OK);
    let mut body = res_slow.into_body().into_data_stream();
    assert!(futures_util::StreamExt::next(&mut body)
        .await
        .unwrap()
        .is_ok());
    drop(body);
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if cancelled.load(Ordering::SeqCst) >= 1 && rt.in_flight.load(Ordering::Acquire) == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("client disconnect should cancel upstream and release concurrency permit");
    let (uncapped_enabled, uncapped_reason): (i64, Option<String>) =
        sqlx::query_as("SELECT enabled, disabled_reason FROM gateway_keys WHERE id = ?")
            .bind(slow_gateway_key_id)
            .fetch_one(&h.state.db)
            .await
            .unwrap();
    assert_eq!(uncapped_enabled, 1);
    assert_eq!(uncapped_reason, None);

    // 2. Mid-stream disconnect before final usage on a capped key persists the unknown_cost lock.
    sqlx::query("UPDATE gateway_keys SET spend_limit_nano_usd = 1000000 WHERE id = ?")
        .bind(slow_gateway_key_id)
        .execute(&h.state.db)
        .await
        .unwrap();
    h.state.reload_config().await.unwrap();

    let res_slow_capped = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/messages")
                .header("x-api-key", &gk)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "claude-3-7-sonnet-20250219", "stream": true}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_slow_capped.status(), StatusCode::OK);
    let mut capped_body = res_slow_capped.into_body().into_data_stream();
    assert!(futures_util::StreamExt::next(&mut capped_body)
        .await
        .unwrap()
        .is_ok());
    drop(capped_body);
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if cancelled.load(Ordering::SeqCst) >= 2 {
                let state: (i64, Option<String>) = sqlx::query_as(
                    "SELECT enabled, disabled_reason FROM gateway_keys WHERE id = ?",
                )
                .bind(slow_gateway_key_id)
                .fetch_one(&h.state.db)
                .await
                .unwrap();
                if state == (0, Some("unknown_cost".to_string())) {
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("mid-stream disconnect on capped key should persist the unknown-cost lock");
    let (gateway_key_enabled, disabled_reason): (i64, Option<String>) =
        sqlx::query_as("SELECT enabled, disabled_reason FROM gateway_keys WHERE id = ?")
            .bind(slow_gateway_key_id)
            .fetch_one(&h.state.db)
            .await
            .unwrap();
    assert_eq!(gateway_key_enabled, 0);
    assert_eq!(disabled_reason.as_deref(), Some("unknown_cost"));
    assert_eq!(rt.in_flight.load(Ordering::Acquire), 0);
}

#[tokio::test]
async fn test_concurrent_requests_timeout_and_additional_endpoints() {
    let h = TestHarness::new(true).await;

    let fast_router = Router::new()
        .route(
            "/v1/messages/count_tokens",
            post(|| async { Json(json!({"input_tokens": 123})) }),
        )
        .route(
            "/v1/responses",
            post(|| async {
                Json(json!({
                    "id": "resp_1",
                    "output": [],
                    "usage": {"input_tokens": 10, "output_tokens": 20}
                }))
            }),
        )
        .route(
            "/v1/chat/completions",
            post(|| async {
                tokio::time::sleep(Duration::from_millis(30)).await;
                Json(json!({
                    "choices": [{"message": {"content": "ok"}}],
                    "usage": {"prompt_tokens": 1, "completion_tokens": 1}
                }))
            }),
        );

    let stall_router = Router::new().route(
        "/v1/chat/completions",
        post(|| async {
            tokio::time::sleep(Duration::from_secs(5)).await;
            Json(json!({"choices": []}))
        }),
    );

    let url_fast = spawn_mock_server(fast_router).await;
    let url_stall = spawn_mock_server(stall_router).await;

    // Stall provider with 1s timeout followed by fast provider with 2 keys and max_concurrency = 2
    let p_stall = h
        .add_provider(
            "stall",
            &url_stall,
            &["openai-chat"],
            "sequential",
            &["sk-st"],
            BTreeMap::new(),
            1_000,
            0,
        )
        .await;
    let p_fast = h
        .add_provider(
            "fast",
            &url_fast,
            &["openai-chat", "anthropic", "openai-responses"],
            "round_robin",
            &["sk-f1", "sk-f2"],
            BTreeMap::new(),
            5_000,
            4,
        )
        .await;
    h.attach_to_default_route(&[p_stall, p_fast]).await;
    let gk = h.add_gateway_key("multi", None).await;

    // Timeout failover check
    let res = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/chat/completions")
                .header(AUTHORIZATION, format!("Bearer {gk}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"model": "gpt-4o"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers().get("x-gateway-provider").unwrap(), "fast");

    let timed_out_key = h
        .state
        .runtime
        .config
        .load()
        .gateway_keys
        .get(&sha256_hex(&gk))
        .unwrap();
    assert!(timed_out_key.enabled);
    assert_eq!(timed_out_key.disabled_reason, None);
    assert_eq!(timed_out_key.spend_total_nano_usd, 2_000);

    // /v1/models, /v1/messages/count_tokens, and /v1/responses using the same gateway key
    h.attach_to_default_route(&[p_fast]).await;
    let models_res = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/v1/models")
                .header(AUTHORIZATION, format!("Bearer {gk}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(models_res.status(), StatusCode::OK);
    let models_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(models_res.into_body(), 65536)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(models_json["object"], "list");
    assert!(models_json["data"].as_array().unwrap().len() >= 2);

    let ct_res = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/messages/count_tokens")
                .header("x-api-key", &gk)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "claude-3-7-sonnet-20250219", "messages": []}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ct_res.status(), StatusCode::OK);

    let resp_res = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/responses")
                .header(AUTHORIZATION, format!("Bearer {gk}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "gpt-4o", "input": "hi"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_res.status(), StatusCode::OK);

    // 8 concurrent requests against round-robin pool
    let mut joins = Vec::new();
    for _ in 0..8 {
        let app = h.app.clone();
        let token = gk.clone();
        joins.push(tokio::spawn(async move {
            let r = app
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/v1/chat/completions")
                        .header(AUTHORIZATION, format!("Bearer {token}"))
                        .header(CONTENT_TYPE, "application/json")
                        .body(Body::from(json!({"model": "gpt-4o"}).to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();
            r.status()
        }));
    }
    for j in joins {
        assert_eq!(j.await.unwrap(), StatusCode::OK);
    }
}

#[tokio::test]
async fn test_admin_auth_csrf_ssrf_and_persistence() {
    // allow_private_upstreams = false to verify SSRF protection!
    let h = TestHarness::new(false).await;

    // 1. Unauthenticated blocked
    let unauth = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/admin/providers")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    // 2. Wrong password rejected
    let bad_login = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/login")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"password": "wrong"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_login.status(), StatusCode::UNAUTHORIZED);

    // 3. Valid login issues HttpOnly SameSite=Strict cookie + CSRF token
    let login = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/login")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"password": h.admin_password}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login.status(), StatusCode::OK);
    let set_cookie = login
        .headers()
        .get(SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("SameSite=Strict"));
    let cookie_pair = set_cookie.split(';').next().unwrap().to_string();
    let login_body: Value =
        serde_json::from_slice(&axum::body::to_bytes(login.into_body(), 4096).await.unwrap())
            .unwrap();
    let csrf = login_body["csrf_token"].as_str().unwrap().to_string();

    // 4. Mutation without CSRF fails with 403
    let no_csrf = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/providers")
                .header(COOKIE, &cookie_pair)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"name": "x", "base_url": "https://api.openai.com"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(no_csrf.status(), StatusCode::FORBIDDEN);

    // 5. SSRF URL rejected with 400
    let ssrf = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/providers")
                .header(COOKIE, &cookie_pair)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"name": "evil", "base_url": "http://169.254.169.254/latest/meta-data"})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ssrf.status(), StatusCode::BAD_REQUEST);

    // 6. Valid provider creation + rule tester + audit logs
    let created = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/providers")
                .header(COOKIE, &cookie_pair)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "name": "openai-prod",
                        "base_url": "https://api.openai.com/v1",
                        "keys": "sk-live-secret-1234567890"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let provider_id: i64 =
        sqlx::query_scalar("SELECT id FROM providers WHERE name = 'openai-prod'")
            .fetch_one(&h.state.db)
            .await
            .unwrap();

    let gateway_key_response = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/gateway-keys")
                .header(COOKIE, &cookie_pair)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "name": "mapped-key",
                        "spend_limit_usd": "12.345678901",
                        "model_map": {
                            "gpt-6-luna": {"provider_id": provider_id, "model": "gpt-6.1-sol"}
                        }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(gateway_key_response.status(), StatusCode::CREATED);
    let gateway_key_body: Value = serde_json::from_slice(
        &axum::body::to_bytes(gateway_key_response.into_body(), 4096)
            .await
            .unwrap(),
    )
    .unwrap();
    let gateway_key_id = gateway_key_body["id"].as_i64().unwrap();
    let saved_spend_limit: Option<i64> =
        sqlx::query_scalar("SELECT spend_limit_nano_usd FROM gateway_keys WHERE id = ?")
            .bind(gateway_key_id)
            .fetch_one(&h.state.db)
            .await
            .unwrap();
    assert_eq!(saved_spend_limit, Some(12_345_678_901));

    let update_key = |fields: Value| {
        h.app.clone().oneshot(
            Request::put(format!("/api/admin/gateway-keys/{gateway_key_id}"))
                .header(COOKIE, &cookie_pair)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(fields.to_string()))
                .unwrap(),
        )
    };
    let key_hash = sha256_hex(gateway_key_body["key"].as_str().unwrap());
    let key = || {
        h.state
            .runtime
            .config
            .load()
            .gateway_keys
            .get(&key_hash)
            .unwrap()
    };
    let changed = update_key(json!({"name": "mapped-key"})).await.unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    let saved_map: String = sqlx::query_scalar("SELECT model_map FROM gateway_keys WHERE id = ?")
        .bind(gateway_key_id)
        .fetch_one(&h.state.db)
        .await
        .unwrap();
    let saved_map: Value = serde_json::from_str(&saved_map).unwrap();
    assert_eq!(saved_map["gpt-6-luna"]["provider_id"], provider_id);
    assert_eq!(key().spend_limit_nano_usd, saved_spend_limit);
    for invalid in ["-1", "0.0000000001", "9223372036.854775808", "1.2.3"] {
        let result = update_key(json!({"name":"mapped-key", "spend_limit_usd":invalid}))
            .await
            .unwrap();
        assert_eq!(result.status(), StatusCode::BAD_REQUEST);
    }

    // Lowering a cap counts existing spend. Enabling alone cannot bypass it.
    sqlx::query("UPDATE gateway_keys SET spend_total_nano_usd = 100 WHERE id = ?")
        .bind(gateway_key_id)
        .execute(&h.state.db)
        .await
        .unwrap();
    for (fields, expected_reason) in [
        (
            json!({"spend_limit_usd":"0.000000050"}),
            Some("spend_limit"),
        ),
        (json!({"enabled":true}), Some("spend_limit")),
        (json!({"spend_limit_usd":"0.000000200"}), None),
        (json!({"spend_limit_usd":"0"}), Some("spend_limit")),
        (json!({"spend_limit_usd":null}), None),
        (json!({"enabled":false}), Some("manual")),
        (json!({"spend_limit_usd":"12"}), Some("manual")),
        (json!({"enabled":true}), None),
    ] {
        let mut body = fields.clone();
        body["name"] = json!("mapped-key");
        let result = update_key(body).await.unwrap();
        assert_eq!(result.status(), StatusCode::OK, "{fields}");
        assert_eq!(key().enabled, expected_reason.is_none(), "{fields}");
        assert_eq!(
            key().disabled_reason.as_deref(),
            expected_reason,
            "{fields}"
        );
        assert_eq!(key().spend_total_nano_usd, 100);
    }
    sqlx::query(
        "UPDATE gateway_keys SET enabled = 0, disabled_reason = 'unknown_cost' WHERE id = ?",
    )
    .bind(gateway_key_id)
    .execute(&h.state.db)
    .await
    .unwrap();
    h.state.reload_config().await.unwrap();
    let raise = update_key(json!({"name":"mapped-key", "spend_limit_usd":"20"}))
        .await
        .unwrap();
    assert_eq!(raise.status(), StatusCode::OK);
    assert_eq!(key().disabled_reason.as_deref(), Some("unknown_cost"));
    let clear_cap = update_key(json!({"name":"mapped-key", "spend_limit_usd":null}))
        .await
        .unwrap();
    assert_eq!(clear_cap.status(), StatusCode::OK);
    assert!(key().enabled);
    assert_eq!(key().disabled_reason, None);
    sqlx::query(
        "UPDATE gateway_keys SET spend_limit_nano_usd = 20000000000, enabled = 0, disabled_reason = 'unknown_cost' WHERE id = ?",
    )
    .bind(gateway_key_id)
    .execute(&h.state.db)
    .await
    .unwrap();
    h.state.reload_config().await.unwrap();
    let enable = update_key(json!({"name":"mapped-key", "enabled":true}))
        .await
        .unwrap();
    assert_eq!(enable.status(), StatusCode::OK);
    assert!(key().enabled);
    assert_eq!(key().disabled_reason, None);

    let test_rule = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/rules/test")
                .header(COOKIE, &cookie_pair)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"status": 200, "body": "{\"error\":{\"message\":\"insufficient_quota\"}}"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(test_rule.status(), StatusCode::OK);
    let tr_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(test_rule.into_body(), 4096)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(tr_json["action"], "EXHAUSTED");

    // 7. Backup, restore, key rotation, and restart persistence
    let backup_file = h._dir.path().join("backup.sqlite");
    backup_sqlite_to(&h.state.db, &backup_file).await.unwrap();
    assert!(backup_file.exists());

    let bundle = export_config_bundle(&h.state.db).await.unwrap();
    assert_eq!(bundle.providers.len(), 1);
    restore_config_bundle(&h.state.db, &bundle, false)
        .await
        .unwrap();
    h.state.reload_config().await.unwrap();
    assert_eq!(key().id, gateway_key_id);
    assert_eq!(key().spend_limit_nano_usd, Some(20_000_000_000));
    assert_eq!(key().spend_total_nano_usd, 100);

    let rotated = rotate_encryption_key(
        &h.state.db,
        h.state.config.encryption_key.as_str(),
        "brand-new-rotated-encryption-key-32b!",
    )
    .await
    .unwrap();
    assert_eq!(rotated, 1);

    // Simulate restart by opening fresh pool against the same DB path
    let db_path = h.state.config.database_path.clone();
    let pool2 = init_pool(&db_path, 4).await.unwrap();
    let enc: String = sqlx::query_scalar("SELECT key_enc FROM provider_keys LIMIT 1")
        .fetch_one(&pool2)
        .await
        .unwrap();
    assert_eq!(
        decrypt_secret(&enc, "brand-new-rotated-encryption-key-32b!")
            .unwrap()
            .as_str(),
        "sk-live-secret-1234567890"
    );
    assert!(decrypt_secret(&enc, h.state.config.encryption_key.as_str()).is_err());

    // 8. Health & readiness probes
    let hz = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/healthz")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(hz.status(), StatusCode::OK);
    let rz = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/readyz")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rz.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_malformed_upstream_embedded_200_error_and_spa_assets() {
    let h = TestHarness::new(true).await;

    // Provider 1 returns HTTP 200 with embedded JSON error
    let p1_router = Router::new().route(
        "/v1/chat/completions",
        post(|| async {
            Json(json!({
                "error": { "message": "credit balance is too low" }
            }))
        }),
    );
    // Provider 2 returns empty HTTP 200 SSE stream (malformed)
    let p2_router = Router::new().route(
        "/v1/chat/completions",
        post(|| async {
            Response::builder()
                .status(200)
                .header(CONTENT_TYPE, "text/event-stream")
                .body(Body::empty())
                .unwrap()
        }),
    );
    // Provider 3 returns healthy completion
    let p3_router = Router::new().route(
        "/v1/chat/completions",
        post(|| async {
            Json(json!({
                "choices": [{"message": {"role": "assistant", "content": "recovered"}}],
                "usage": {"prompt_tokens": 12, "completion_tokens": 8}
            }))
        }),
    );

    let url1 = spawn_mock_server(p1_router).await;
    let url2 = spawn_mock_server(p2_router).await;
    let url3 = spawn_mock_server(p3_router).await;

    let p1 = h
        .add_provider(
            "json-err-200",
            &url1,
            &["openai-chat"],
            "sequential",
            &["sk-1"],
            BTreeMap::new(),
            5_000,
            0,
        )
        .await;
    let p2 = h
        .add_provider(
            "empty-sse",
            &url2,
            &["openai-chat"],
            "sequential",
            &["sk-2"],
            BTreeMap::new(),
            5_000,
            0,
        )
        .await;
    let p3 = h
        .add_provider(
            "healthy",
            &url3,
            &["openai-chat"],
            "sequential",
            &["sk-3"],
            BTreeMap::new(),
            5_000,
            0,
        )
        .await;
    h.attach_to_default_route(&[p1, p2, p3]).await;

    let gk = h.add_gateway_key("k-malformed", None).await;
    let res = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/chat/completions")
                .header(AUTHORIZATION, format!("Bearer {gk}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"model": "gpt-4o"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers().get("x-gateway-provider").unwrap(), "healthy");
    assert_eq!(res.headers().get("x-gateway-attempts").unwrap(), "3");

    // Verify embedded React dashboard HTML is served at `/`
    let spa = h
        .app
        .clone()
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(spa.status(), StatusCode::OK);
    let html = String::from_utf8(
        axum::body::to_bytes(spa.into_body(), 65536)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(html.contains("<div id=\"root\">"));
    assert!(html.contains("/assets/"));
}

#[tokio::test]
async fn test_cost_rollup_retention_and_legacy_d1_import() {
    let h = TestHarness::new(true).await;
    let day_ms: i64 = 86_400_000;
    let old_ts = 20 * day_ms + 3_600_000; // completed historical UTC day

    sqlx::query(
        "INSERT INTO request_logs (ts, format, path, model, upstream_model, provider_id, gateway_key_id, status, latency_ms, cost_nano_usd, cache_tokens, cache_write_tokens, cache_read_savings_nano_usd)
         VALUES (?, 'anthropic', '/v1/messages', 'claude-sonnet-4', 'claude-sonnet-4', 1, 1, 200, 120, 5000000, 100, 50, 200000)",
    )
    .bind(old_ts)
    .execute(&h.state.db)
    .await
    .unwrap();

    // Direct delete before rollup is blocked by SQLite trigger
    let blocked = sqlx::query("DELETE FROM request_logs")
        .execute(&h.state.db)
        .await;
    assert!(blocked.is_err());

    // Roll up completed days, then clean up old rolled logs
    let ref_time = 50 * day_ms;
    rollup_completed_days(&h.state.db, ref_time).await.unwrap();
    let deleted = cleanup_rolled_logs(&h.state.db, ref_time).await.unwrap();
    assert_eq!(deleted, 1);

    let rolled_cost: i64 =
        sqlx::query_scalar("SELECT cost_nano_usd FROM daily_cost_rollup LIMIT 1")
            .fetch_one(&h.state.db)
            .await
            .unwrap();
    assert_eq!(rolled_cost, 5_000_000);

    // Create a mock legacy Cloudflare D1 SQLite database and import it with key re-encryption
    let legacy_path = h._dir.path().join("legacy-d1.sqlite");
    let legacy_pool = init_pool(&legacy_path, 2).await.unwrap();
    let legacy_secret = "old-cloudflare-d1-encryption-key-1234";
    let legacy_enc = encrypt_secret("sk-from-cloudflare-d1", legacy_secret)
        .unwrap()
        .strip_prefix("v1:")
        .unwrap()
        .to_string();

    let pid = sqlx::query(
        "INSERT INTO providers (name, base_url, formats, key_strategy) VALUES ('cf-relay', 'https://relay.example.com', '[\"anthropic\"]', 'round_robin')",
    )
    .execute(&legacy_pool)
    .await
    .unwrap()
    .last_insert_rowid();
    sqlx::query(
        "INSERT INTO provider_keys (provider_id, alias, key_enc, key_hint, priority) VALUES (?, 'cf-key-1', ?, 'sk-fro…d1', 0)",
    )
    .bind(pid)
    .bind(&legacy_enc)
    .execute(&legacy_pool)
    .await
    .unwrap();
    legacy_pool.close().await;

    let (provs, keys, routes) = import_from_legacy_sqlite(
        &h.state.db,
        &legacy_path,
        Some(legacy_secret),
        h.state.config.encryption_key.as_str(),
        false,
    )
    .await
    .unwrap();
    assert_eq!(provs, 1);
    assert_eq!(keys, 1);
    assert!(routes >= 1);

    let imported_enc: String = sqlx::query_scalar("SELECT key_enc FROM provider_keys LIMIT 1")
        .fetch_one(&h.state.db)
        .await
        .unwrap();
    assert_eq!(
        decrypt_secret(&imported_enc, h.state.config.encryption_key.as_str())
            .unwrap()
            .as_str(),
        "sk-from-cloudflare-d1"
    );
}

#[tokio::test]
async fn test_image_format_migration_and_default_provider_formats() {
    let h = TestHarness::new(true).await;

    // Simulate pre-0002 providers: one OpenAI-chat relay and one Anthropic-only provider.
    let relay_id = h
        .add_provider(
            "legacy-relay",
            "https://relay.example.com",
            &["anthropic", "openai-chat", "openai-responses"],
            "sequential",
            &["sk-legacy"],
            BTreeMap::new(),
            10_000,
            0,
        )
        .await;
    let anthropic_id = h
        .add_provider(
            "anthropic-only",
            "https://anthropic.example.com",
            &["anthropic"],
            "sequential",
            &["sk-anth"],
            BTreeMap::new(),
            10_000,
            0,
        )
        .await;

    sqlx::raw_sql(include_str!("../migrations/0002_enable_image_formats.sql"))
        .execute(&h.state.db)
        .await
        .unwrap();
    h.state.reload_config().await.unwrap();

    let cfg = h.state.runtime.config.load();
    let relay = cfg.providers.get(&relay_id).unwrap();
    assert!(relay
        .formats
        .contains(&ai_relay_gateway::db::models::WireFormat::OpenAiImageGeneration));
    assert!(relay
        .formats
        .contains(&ai_relay_gateway::db::models::WireFormat::OpenAiImageEdit));

    let anth = cfg.providers.get(&anthropic_id).unwrap();
    assert!(!anth
        .formats
        .contains(&ai_relay_gateway::db::models::WireFormat::OpenAiImageGeneration));
    assert!(!anth
        .formats
        .contains(&ai_relay_gateway::db::models::WireFormat::OpenAiImageEdit));

    // Also verify a newly created provider with omitted `formats` accepts /v1/images/generations
    let upstream = Router::new().route(
        "/v1/images/generations",
        post(|| async { Json(json!({"created": 1, "data": [{"b64_json": "AAAA"}]})) }),
    );
    let upstream_url = spawn_mock_server(upstream).await;
    let login = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/login")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"password": h.admin_password}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login.status(), StatusCode::OK);
    let cookie = login
        .headers()
        .get(SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let login_body: Value =
        serde_json::from_slice(&axum::body::to_bytes(login.into_body(), 4096).await.unwrap())
            .unwrap();
    let csrf = login_body["csrf_token"].as_str().unwrap().to_string();
    let create_res = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/providers")
                .header(CONTENT_TYPE, "application/json")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::from(
                    json!({
                        "name": "default-formats-relay",
                        "base_url": upstream_url,
                        "keys": "sk-default-img",
                        "add_to_default": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_res.status(), StatusCode::CREATED);

    let gateway_key = h.add_gateway_key("default-img-test", None).await;
    let img_res = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/images/generations")
                .header(AUTHORIZATION, format!("Bearer {gateway_key}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "gpt-image-1", "prompt": "sunset"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(img_res.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_responses_only_provider_key_test_fallback_and_no_cooldown() {
    let h = TestHarness::new(true).await;

    let chat_hits = Arc::new(AtomicUsize::new(0));
    let responses_hits = Arc::new(AtomicUsize::new(0));
    let chat_hits_srv = chat_hits.clone();
    let responses_hits_srv = responses_hits.clone();

    let upstream_url = spawn_mock_server(
        Router::new()
            .route(
                "/v1/chat/completions",
                post(move || {
                    let chat_hits = chat_hits_srv.clone();
                    async move {
                        chat_hits.fetch_add(1, Ordering::SeqCst);
                        (
                            StatusCode::FORBIDDEN,
                            Json(json!({
                                "error": {
                                    "message": "API 接口 /v1/chat/completions 已关闭 (request id: 20261217063003)"
                                }
                            })),
                        )
                    }
                }),
            )
            .route(
                "/v1/responses",
                post(move |Json(body): Json<Value>| {
                    let responses_hits = responses_hits_srv.clone();
                    async move {
                        responses_hits.fetch_add(1, Ordering::SeqCst);
                        let model = body["model"].as_str().unwrap_or("");
                        if model == "stream-only-model" && body["stream"].as_bool() != Some(true) {
                            return (
                                StatusCode::BAD_REQUEST,
                                Json(json!({
                                    "error": { "message": "Stream must be set to true" }
                                })),
                            )
                                .into_response();
                        }
                        if body["stream"].as_bool() == Some(true) {
                            return (
                                [(CONTENT_TYPE, "text/event-stream")],
                                "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\",\"error\":null}}\n\n",
                            )
                                .into_response();
                        }
                        (
                            StatusCode::OK,
                            Json(json!({
                                "id": "resp_123",
                                "object": "response",
                                "status": "completed",
                                "error": null,
                                "output": [{
                                    "type": "message",
                                    "role": "assistant",
                                    "content": [{"type": "output_text", "text": "ok"}]
                                }],
                                "usage": {"input_tokens": 2, "output_tokens": 1}
                            })),
                        )
                            .into_response()
                    }
                }),
            ),
    )
    .await;

    let pid = h
        .add_provider(
            "responses-only-relay",
            &upstream_url,
            &["anthropic", "openai-chat", "openai-responses"],
            "sequential",
            &["sk-responses-only"],
            BTreeMap::new(),
            5_000,
            0,
        )
        .await;
    h.add_model_price("gpt-6.3-astra").await;
    sqlx::query("UPDATE providers SET test_model = 'gpt-6.3-astra' WHERE id = ?")
        .bind(pid)
        .execute(&h.state.db)
        .await
        .unwrap();
    h.attach_to_default_route(&[pid]).await;
    h.state.reload_config().await.unwrap();

    // Sign in as admin to exercise POST /api/admin/keys/:id/test
    let login = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/login")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"password": h.admin_password}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let cookie = login
        .headers()
        .get(SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let login_body: Value =
        serde_json::from_slice(&axum::body::to_bytes(login.into_body(), 4096).await.unwrap())
            .unwrap();
    let csrf = login_body["csrf_token"].as_str().unwrap().to_string();

    let key = h.state.runtime.config.load().keys_by_provider[&pid][0].clone();

    // 1. Key test tries /v1/chat/completions (403 closed) and falls back to /v1/responses (200 JSON with "error": null).
    let test_res = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/admin/keys/{}/test", key.id))
                .header(CONTENT_TYPE, "application/json")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(test_res.status(), StatusCode::OK);
    let test_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(test_res.into_body(), 8192)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(test_json["ok"], true);
    assert!(test_json["message"]
        .as_str()
        .unwrap()
        .contains("/v1/responses"));
    assert_eq!(chat_hits.load(Ordering::SeqCst), 1);
    assert_eq!(responses_hits.load(Ordering::SeqCst), 1);
    let health = h.state.runtime.key_runtime(&key).health();
    assert_eq!(
        health.status,
        ai_relay_gateway::db::models::KeyStatus::Active
    );
    assert_eq!(health.cooldown_until, None);

    // 2. Key test also succeeds when /v1/responses requires stream=true.
    sqlx::query("UPDATE providers SET test_model = 'stream-only-model' WHERE id = ?")
        .bind(pid)
        .execute(&h.state.db)
        .await
        .unwrap();
    h.state.reload_config().await.unwrap();
    let stream_test_res = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/admin/keys/{}/test", key.id))
                .header(CONTENT_TYPE, "application/json")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(stream_test_res.status(), StatusCode::OK);
    let stream_test_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(stream_test_res.into_body(), 8192)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(stream_test_json["ok"], true);

    // 3. A 403 on /v1/chat/completions does NOT put the key on cooldown; /v1/responses immediately works (non-streaming JSON with "error": null).
    let gk = h.add_gateway_key("responses-only-gk", None).await;
    let chat_res = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/chat/completions")
                .header(AUTHORIZATION, format!("Bearer {gk}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "gpt-6.3-astra", "messages": [{"role": "user", "content": "hi"}]}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(chat_res.status(), StatusCode::TOO_MANY_REQUESTS);
    let health_after_403 = h.state.runtime.key_runtime(&key).health();
    assert_eq!(
        health_after_403.status,
        ai_relay_gateway::db::models::KeyStatus::Active
    );
    assert_eq!(health_after_403.cooldown_until, None);

    let resp_res = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/responses")
                .header(AUTHORIZATION, format!("Bearer {gk}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "gpt-6.3-astra", "input": "hi"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_res.status(), StatusCode::OK);
    assert_eq!(resp_res.headers()["x-gateway-attempts"], "1");
    let resp_body: Value = serde_json::from_slice(
        &axum::body::to_bytes(resp_res.into_body(), 8192)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(resp_body["id"], "resp_123");
}

#[tokio::test]
async fn test_transient_upstream_errors_keep_retrying_without_circuit_lockout() {
    let h = TestHarness::new(true).await;
    sqlx::query("UPDATE settings SET value = '20' WHERE key = 'retry_base_backoff_ms'")
        .execute(&h.state.db)
        .await
        .unwrap();
    sqlx::query("UPDATE settings SET value = '8' WHERE key = 'max_attempts'")
        .execute(&h.state.db)
        .await
        .unwrap();
    h.state.reload_config().await.unwrap();

    // Single provider that suffers 5 consecutive transient errors (502, 503, empty SSE, 502, 504),
    // succeeds on attempt 6, then fails 8 straight attempts (full request cap), then succeeds
    // immediately on the very next request with no cooldown or half-open lockout, then fails twice
    // with 429 (no Retry-After) and succeeds on attempt 3.
    let hits = Arc::new(AtomicUsize::new(0));
    let server_hits = hits.clone();
    let url = spawn_mock_server(Router::new().route(
        "/v1/responses",
        post(move || {
            let hits = server_hits.clone();
            async move {
                match hits.fetch_add(1, Ordering::SeqCst) {
                    0 | 3 => (
                        StatusCode::BAD_GATEWAY,
                        Json(json!({"error": {"message": "bad gateway"}})),
                    )
                        .into_response(),
                    1 => (
                        StatusCode::SERVICE_UNAVAILABLE,
                        Json(json!({"error": {"message": "temporarily unavailable"}})),
                    )
                        .into_response(),
                    2 => Response::builder()
                        .status(200)
                        .header(CONTENT_TYPE, "text/event-stream")
                        .body(Body::empty())
                        .unwrap(),
                    4 => (
                        StatusCode::GATEWAY_TIMEOUT,
                        Json(json!({"error": {"message": "upstream timeout"}})),
                    )
                        .into_response(),
                    5 | 14 | 17 => (
                        [(CONTENT_TYPE, "text/event-stream")],
                        "event: response.created\ndata: {\"type\":\"response.created\"}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":1,\"output_tokens\":1}}}\n\n",
                    )
                        .into_response(),
                    6..=13 => (
                        StatusCode::BAD_GATEWAY,
                        Json(json!({"error": {"message": "upstream blip"}})),
                    )
                        .into_response(),
                    15 | 16 => (
                        StatusCode::TOO_MANY_REQUESTS,
                        Json(json!({"error": {"message": "busy, try again"}})),
                    )
                        .into_response(),
                    _ => (
                        StatusCode::SERVICE_UNAVAILABLE,
                        Json(json!({"error": {"message": "forced failure"}})),
                    )
                        .into_response(),
                }
            }
        }),
    ))
    .await;

    let pid = h
        .add_provider(
            "dobuos",
            &url,
            &["openai-responses"],
            "sequential",
            &["sk-dobuos"],
            BTreeMap::new(),
            5_000,
            0,
        )
        .await;
    h.attach_to_default_route(&[pid]).await;
    h.add_model_price("gpt-6.3-astra").await;
    let gateway_key = h.add_gateway_key("retry-test", None).await;
    sqlx::query("UPDATE gateway_keys SET spend_limit_nano_usd = 1000000 WHERE key_hash = ?")
        .bind(sha256_hex(&gateway_key))
        .execute(&h.state.db)
        .await
        .unwrap();
    h.state.reload_config().await.unwrap();

    let send = || {
        h.app.clone().oneshot(
            Request::post("/v1/responses")
                .header(AUTHORIZATION, format!("Bearer {gateway_key}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"model":"gpt-6.3-astra","input":"hi","stream":true}"#,
                ))
                .unwrap(),
        )
    };

    // 1. Retries past 5 consecutive failures and succeeds on attempt 6 without opening/half-opening.
    let res1 = send().await.unwrap();
    assert_eq!(res1.status(), StatusCode::OK);
    assert_eq!(res1.headers()["x-gateway-attempts"], "6");
    let body1 = axum::body::to_bytes(res1.into_body(), 4096).await.unwrap();
    assert!(std::str::from_utf8(&body1)
        .unwrap()
        .contains("response.created"));
    let snap1 = h
        .state
        .runtime
        .provider_circuit(pid)
        .snapshot(pid, chrono::Utc::now().timestamp_millis());
    assert_eq!(
        snap1.state,
        ai_relay_gateway::domain::runtime::CircuitState::Closed
    );
    assert_eq!(snap1.open_until_ms, None);
    assert_eq!(snap1.total_failures, 5);
    assert_eq!(snap1.total_successes, 1);

    // 2. Exhausting all 8 attempts returns 502, STILL keeps circuit closed (no cooldown / half-open),
    //    and the very next request succeeds on attempt 1.
    let res2 = send().await.unwrap();
    assert_eq!(res2.status(), StatusCode::BAD_GATEWAY);
    assert_eq!(res2.headers()["x-gateway-attempts"], "8");
    let snap2 = h
        .state
        .runtime
        .provider_circuit(pid)
        .snapshot(pid, chrono::Utc::now().timestamp_millis());
    assert_eq!(
        snap2.state,
        ai_relay_gateway::domain::runtime::CircuitState::Closed
    );
    assert_eq!(snap2.open_until_ms, None);

    let res3 = send().await.unwrap();
    assert_eq!(res3.status(), StatusCode::OK);
    assert_eq!(res3.headers()["x-gateway-attempts"], "1");

    // 3. Short-lived 429 without Retry-After retries across rounds and succeeds on attempt 3.
    let res4 = send().await.unwrap();
    assert_eq!(res4.status(), StatusCode::OK);
    assert_eq!(res4.headers()["x-gateway-attempts"], "3");
    assert_eq!(hits.load(Ordering::SeqCst), 18);

    // 4. Multi-provider route tries provider 2 before retrying provider 1 in round 2.
    let p1_hits = Arc::new(AtomicUsize::new(0));
    let p2_hits = Arc::new(AtomicUsize::new(0));
    let p1_srv = p1_hits.clone();
    let p2_srv = p2_hits.clone();
    let url_p1 = spawn_mock_server(Router::new().route(
        "/v1/responses",
        post(move || {
            let hits = p1_srv.clone();
            async move {
                if hits.fetch_add(1, Ordering::SeqCst) == 0 {
                    (StatusCode::BAD_GATEWAY, "p1 blip").into_response()
                } else {
                    Json(json!({
                        "id": "from-p1-round-2",
                        "output": [],
                        "usage": {"input_tokens": 1, "output_tokens": 1}
                    }))
                    .into_response()
                }
            }
        }),
    ))
    .await;
    let url_p2 = spawn_mock_server(Router::new().route(
        "/v1/responses",
        post(move || {
            let hits = p2_srv.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                (StatusCode::SERVICE_UNAVAILABLE, "p2 blip").into_response()
            }
        }),
    ))
    .await;
    let p1 = h
        .add_provider(
            "multi-p1",
            &url_p1,
            &["openai-responses"],
            "sequential",
            &["sk-p1"],
            BTreeMap::new(),
            5_000,
            0,
        )
        .await;
    let p2 = h
        .add_provider(
            "multi-p2",
            &url_p2,
            &["openai-responses"],
            "sequential",
            &["sk-p2"],
            BTreeMap::new(),
            5_000,
            0,
        )
        .await;
    h.attach_to_default_route(&[p1, p2]).await;

    let multi_res = send().await.unwrap();
    assert_eq!(multi_res.status(), StatusCode::OK);
    assert_eq!(multi_res.headers()["x-gateway-provider"], "multi-p1");
    assert_eq!(multi_res.headers()["x-gateway-attempts"], "3");
    assert_eq!(p1_hits.load(Ordering::SeqCst), 2);
    assert_eq!(p2_hits.load(Ordering::SeqCst), 1);

    // 5. Explicit opt-in circuit breaker threshold > 0 still opens after threshold and closes when disabled.
    h.attach_to_default_route(&[pid]).await;
    sqlx::query("UPDATE providers SET cb_failure_threshold = 1, cb_cooldown_s = 60 WHERE id = ?")
        .bind(pid)
        .execute(&h.state.db)
        .await
        .unwrap();
    h.state.reload_config().await.unwrap();

    let cb_res = send().await.unwrap();
    assert_eq!(cb_res.status(), StatusCode::BAD_GATEWAY);
    assert_eq!(cb_res.headers()["x-gateway-attempts"], "1");
    let snap_open = h
        .state
        .runtime
        .provider_circuit(pid)
        .snapshot(pid, chrono::Utc::now().timestamp_millis());
    assert_eq!(
        snap_open.state,
        ai_relay_gateway::domain::runtime::CircuitState::Open
    );

    // Migration 0006 resets cb_failure_threshold and retry_budget_percent to 0 and closes the circuit.
    sqlx::query("UPDATE settings SET value = '25' WHERE key = 'retry_budget_percent'")
        .execute(&h.state.db)
        .await
        .unwrap();
    sqlx::raw_sql(include_str!(
        "../migrations/0006_disable_provider_circuit_breaker_by_default.sql"
    ))
    .execute(&h.state.db)
    .await
    .unwrap();
    h.state.reload_config().await.unwrap();

    let cfg = h.state.runtime.config.load();
    assert_eq!(cfg.providers[&pid].cb_failure_threshold, 0);
    assert_eq!(cfg.settings.retry_budget_percent, 0);
    let snap_reset = h
        .state
        .runtime
        .provider_circuit(pid)
        .snapshot(pid, chrono::Utc::now().timestamp_millis());
    assert_eq!(
        snap_reset.state,
        ai_relay_gateway::domain::runtime::CircuitState::Closed
    );
}

#[tokio::test]
async fn test_provider_supports_streaming_option_proxy_admin_backup_and_failover() {
    use axum::http::header::ACCEPT;
    use tokio::sync::Mutex;

    let h = TestHarness::new(true).await;
    sqlx::query("UPDATE settings SET value = '20' WHERE key = 'retry_base_backoff_ms'")
        .execute(&h.state.db)
        .await
        .unwrap();
    h.state.reload_config().await.unwrap();

    // 1. Admin API: default supports_streaming=true, explicit supports_streaming=false, and PUT toggle.
    let login = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/login")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"password": h.admin_password}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login.status(), StatusCode::OK);
    let cookie = login
        .headers()
        .get(SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let login_body: Value =
        serde_json::from_slice(&axum::body::to_bytes(login.into_body(), 4096).await.unwrap())
            .unwrap();
    let csrf = login_body["csrf_token"].as_str().unwrap().to_string();

    type CapturedChatReq = (Value, Option<String>);
    let captured_chat: Arc<Mutex<Vec<CapturedChatReq>>> = Arc::new(Mutex::new(Vec::new()));
    let captured_resp: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let captured_anth: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let captured_chat_srv = captured_chat.clone();
    let captured_resp_srv = captured_resp.clone();
    let captured_anth_srv = captured_anth.clone();

    let non_stream_url = spawn_mock_server(
        Router::new()
            .route(
                "/v1/chat/completions",
                post(move |headers: axum::http::HeaderMap, Json(body): Json<Value>| {
                    let captured = captured_chat_srv.clone();
                    async move {
                        let accept = headers
                            .get(ACCEPT)
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_string);
                        captured.lock().await.push((body.clone(), accept));
                        if body.get("stream").and_then(Value::as_bool) == Some(true) {
                            return (
                                StatusCode::BAD_REQUEST,
                                Json(json!({"error": {"message": "streaming not supported"}})),
                            )
                                .into_response();
                        }
                        if body.get("stream_options").is_some() {
                            return (
                                StatusCode::BAD_REQUEST,
                                Json(json!({"error": {"message": "stream_options requires stream=true"}})),
                            )
                                .into_response();
                        }
                        Json(json!({
                            "id": "chatcmpl-nonstream",
                            "object": "chat.completion",
                            "created": 1700000000,
                            "model": "gemini-4-neon",
                            "choices": [{
                                "index": 0,
                                "message": {
                                    "role": "assistant",
                                    "content": "Hello from non-streaming chat!",
                                    "reasoning_content": "Brief reasoning",
                                    "tool_calls": [{
                                        "id": "call_chat_1",
                                        "type": "function",
                                        "function": {"name": "lookup", "arguments": "{\"q\":\"rust\"}"}
                                    }]
                                },
                                "finish_reason": "tool_calls"
                            }],
                            "usage": {
                                "prompt_tokens": 100,
                                "completion_tokens": 40,
                                "total_tokens": 140
                            }
                        }))
                        .into_response()
                    }
                }),
            )
            .route(
                "/v1/responses",
                post(move |Json(body): Json<Value>| {
                    let captured = captured_resp_srv.clone();
                    async move {
                        captured.lock().await.push(body.clone());
                        if body.get("stream").and_then(Value::as_bool) == Some(true) {
                            return (
                                StatusCode::BAD_GATEWAY,
                                Json(json!({"error": {"message": "streaming unsupported"}})),
                            )
                                .into_response();
                        }
                        Json(json!({
                            "id": "resp-nonstream",
                            "object": "response",
                            "created_at": 1700000000,
                            "status": "completed",
                            "model": "gpt-6.3-astra",
                            "output": [
                                {
                                    "id": "msg_nonstream",
                                    "type": "message",
                                    "status": "completed",
                                    "role": "assistant",
                                    "content": [{"type": "output_text", "text": "Hello from responses!", "annotations": []}]
                                },
                                {
                                    "id": "fc_nonstream",
                                    "type": "function_call",
                                    "status": "completed",
                                    "call_id": "call_resp_1",
                                    "name": "read_file",
                                    "arguments": "{\"path\":\"Cargo.toml\"}"
                                }
                            ],
                            "usage": {
                                "input_tokens": 200,
                                "output_tokens": 55,
                                "total_tokens": 255
                            }
                        }))
                        .into_response()
                    }
                }),
            )
            .route(
                "/v1/messages",
                post(move |Json(body): Json<Value>| {
                    let captured = captured_anth_srv.clone();
                    async move {
                        captured.lock().await.push(body.clone());
                        if body.get("stream").and_then(Value::as_bool) == Some(true) {
                            return (
                                StatusCode::BAD_REQUEST,
                                Json(json!({"type": "error", "error": {"type": "invalid_request_error", "message": "streaming unsupported"}})),
                            )
                                .into_response();
                        }
                        Json(json!({
                            "id": "msg-nonstream",
                            "type": "message",
                            "role": "assistant",
                            "model": "claude-sonnet-5-5",
                            "content": [
                                {"type": "thinking", "thinking": "Thinking...", "signature": "sig_1"},
                                {"type": "text", "text": "Hello from Anthropic!"},
                                {"type": "tool_use", "id": "toolu_1", "name": "bash", "input": {"cmd": "pwd"}}
                            ],
                            "stop_reason": "tool_use",
                            "stop_sequence": null,
                            "usage": {
                                "input_tokens": 80,
                                "output_tokens": 30
                            }
                        }))
                        .into_response()
                    }
                }),
            ),
    )
    .await;

    // Create provider with default supports_streaming (true) via Admin API
    let create_default = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/providers")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "name": "default-stream-provider",
                        "base_url": non_stream_url,
                        "keys": "sk-default-stream",
                        "add_to_default": false
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_default.status(), StatusCode::CREATED);
    let default_created: Value = serde_json::from_slice(
        &axum::body::to_bytes(create_default.into_body(), 4096)
            .await
            .unwrap(),
    )
    .unwrap();
    let default_pid = default_created["id"].as_i64().unwrap();

    // Create provider with supports_streaming=false via Admin API
    let create_non_stream = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/providers")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "name": "non-stream-provider",
                        "base_url": non_stream_url,
                        "supports_streaming": false,
                        "keys": "sk-non-stream",
                        "add_to_default": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_non_stream.status(), StatusCode::CREATED);
    let non_stream_created: Value = serde_json::from_slice(
        &axum::body::to_bytes(create_non_stream.into_body(), 4096)
            .await
            .unwrap(),
    )
    .unwrap();
    let non_stream_pid = non_stream_created["id"].as_i64().unwrap();

    // Verify GET /api/admin/providers exposes supports_streaming accurately
    let list_res = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/admin/providers")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_res.status(), StatusCode::OK);
    let list_body: Value = serde_json::from_slice(
        &axum::body::to_bytes(list_res.into_body(), 32_768)
            .await
            .unwrap(),
    )
    .unwrap();
    let providers = list_body["providers"].as_array().unwrap();
    assert_eq!(
        providers.iter().find(|p| p["id"] == default_pid).unwrap()["supports_streaming"],
        true
    );
    assert_eq!(
        providers
            .iter()
            .find(|p| p["id"] == non_stream_pid)
            .unwrap()["supports_streaming"],
        false
    );

    // Toggle supports_streaming via PUT /api/admin/providers/:id and back to false
    let toggle_on = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/admin/providers/{non_stream_pid}"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"supports_streaming": true}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(toggle_on.status(), StatusCode::OK);
    assert!(h.state.runtime.config.load().providers[&non_stream_pid].supports_streaming);

    let toggle_off = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/admin/providers/{non_stream_pid}"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"supports_streaming": false}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(toggle_off.status(), StatusCode::OK);
    assert!(!h.state.runtime.config.load().providers[&non_stream_pid].supports_streaming);

    // 2. Backup/restore preserves supports_streaming=false and defaults missing field to true.
    let bundle = export_config_bundle(&h.state.db).await.unwrap();
    assert!(
        !bundle
            .providers
            .iter()
            .find(|p| p.name == "non-stream-provider")
            .unwrap()
            .supports_streaming
    );
    let mut bundle_val = serde_json::to_value(&bundle).unwrap();
    // Simulate a pre-migration backup missing `supports_streaming` on the default provider
    for p in bundle_val["providers"].as_array_mut().unwrap() {
        if p["name"] == "default-stream-provider" {
            p.as_object_mut().unwrap().remove("supports_streaming");
        }
    }
    let decoded_bundle: ai_relay_gateway::db::ConfigBackupBundle =
        serde_json::from_value(bundle_val).unwrap();
    assert!(
        decoded_bundle
            .providers
            .iter()
            .find(|p| p.name == "default-stream-provider")
            .unwrap()
            .supports_streaming
    );
    restore_config_bundle(&h.state.db, &decoded_bundle, true)
        .await
        .unwrap();
    h.state.reload_config().await.unwrap();
    let reloaded = h.state.runtime.config.load();
    let restored_non_stream_pid = reloaded
        .providers
        .values()
        .find(|p| p.name == "non-stream-provider")
        .unwrap()
        .id;
    assert!(!reloaded.providers[&restored_non_stream_pid].supports_streaming);
    assert!(
        reloaded
            .providers
            .values()
            .find(|p| p.name == "default-stream-provider")
            .unwrap()
            .supports_streaming
    );

    h.add_model_price("gemini-4-neon").await;
    h.add_model_price("gpt-6.3-astra").await;
    h.add_model_price("claude-sonnet-5-5").await;
    h.attach_to_default_route(&[restored_non_stream_pid]).await;
    let gk = h.add_gateway_key("non-stream-client", None).await;

    // 3. OpenAI Chat streaming client -> non-streaming provider
    let chat_res = h
        .app
        .clone()
        .oneshot(
            Request::post("/v1/chat/completions")
                .header(AUTHORIZATION, format!("Bearer {gk}"))
                .header(CONTENT_TYPE, "application/json")
                .header(ACCEPT, "text/event-stream")
                .body(Body::from(
                    json!({
                        "model": "gemini-4-neon",
                        "stream": true,
                        "stream_options": {"include_usage": true},
                        "extra_passthrough": "keep-me",
                        "messages": [{"role": "user", "content": "hi"}]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(chat_res.status(), StatusCode::OK);
    assert!(chat_res.headers()[CONTENT_TYPE]
        .to_str()
        .unwrap()
        .contains("text/event-stream"));
    let chat_body = axum::body::to_bytes(chat_res.into_body(), 16_384)
        .await
        .unwrap();
    let chat_sse = std::str::from_utf8(&chat_body).unwrap();
    assert!(chat_sse.contains("Hello from non-streaming chat!"));
    assert!(chat_sse.contains("\"reasoning_content\":\"Brief reasoning\""));
    assert!(chat_sse.contains("\"index\":0"));
    assert!(chat_sse.contains("\"finish_reason\":\"tool_calls\""));
    assert!(chat_sse.contains("\"completion_tokens\":40"));
    assert!(chat_sse.ends_with("data: [DONE]\n\n"));

    let chat_reqs = captured_chat.lock().await;
    assert_eq!(chat_reqs.len(), 1);
    assert_eq!(chat_reqs[0].0["stream"], false);
    assert!(chat_reqs[0].0.get("stream_options").is_none());
    assert_eq!(chat_reqs[0].0["extra_passthrough"], "keep-me");
    assert_eq!(chat_reqs[0].1.as_deref(), Some("application/json"));
    drop(chat_reqs);

    // 4. OpenAI Responses streaming client -> non-streaming provider
    let resp_res = h
        .app
        .clone()
        .oneshot(
            Request::post("/v1/responses")
                .header(AUTHORIZATION, format!("Bearer {gk}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "model": "gpt-6.3-astra",
                        "stream": true,
                        "input": "hello"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_res.status(), StatusCode::OK);
    assert!(resp_res.headers()[CONTENT_TYPE]
        .to_str()
        .unwrap()
        .contains("text/event-stream"));
    let resp_body = axum::body::to_bytes(resp_res.into_body(), 32_768)
        .await
        .unwrap();
    let resp_sse = std::str::from_utf8(&resp_body).unwrap();
    assert!(resp_sse.contains("event: response.created\n"));
    assert!(resp_sse.contains("event: response.output_text.delta\n"));
    assert!(resp_sse.contains("Hello from responses!"));
    assert!(resp_sse.contains("event: response.function_call_arguments.delta\n"));
    assert!(resp_sse.contains("event: response.output_item.done\n"));
    assert!(resp_sse.contains("event: response.completed\n"));
    assert_eq!(captured_resp.lock().await[0]["stream"], false);

    // 5. Anthropic Messages streaming client -> non-streaming provider
    let anth_res = h
        .app
        .clone()
        .oneshot(
            Request::post("/v1/messages")
                .header("x-api-key", &gk)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "model": "claude-sonnet-5-5",
                        "max_tokens": 128,
                        "stream": true,
                        "messages": [{"role": "user", "content": "hello"}]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(anth_res.status(), StatusCode::OK);
    assert!(anth_res.headers()[CONTENT_TYPE]
        .to_str()
        .unwrap()
        .contains("text/event-stream"));
    let anth_body = axum::body::to_bytes(anth_res.into_body(), 32_768)
        .await
        .unwrap();
    let anth_sse = std::str::from_utf8(&anth_body).unwrap();
    assert!(anth_sse.contains("event: message_start\n"));
    assert!(anth_sse.contains("thinking_delta"));
    assert!(anth_sse.contains("signature_delta"));
    assert!(anth_sse.contains("Hello from Anthropic!"));
    assert!(anth_sse.contains("input_json_delta"));
    assert!(anth_sse.contains("event: message_delta\n"));
    assert!(anth_sse.contains("event: message_stop\n"));
    assert_eq!(captured_anth.lock().await[0]["stream"], false);

    // 6. Non-streaming client request to non-streaming provider stays JSON (not converted to SSE).
    let plain_res = h
        .app
        .clone()
        .oneshot(
            Request::post("/v1/chat/completions")
                .header(AUTHORIZATION, format!("Bearer {gk}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "model": "gemini-4-neon",
                        "stream": false,
                        "messages": [{"role": "user", "content": "plain"}]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(plain_res.status(), StatusCode::OK);
    assert!(plain_res.headers()[CONTENT_TYPE]
        .to_str()
        .unwrap()
        .contains("application/json"));
    let plain_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(plain_res.into_body(), 16_384)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(plain_json["id"], "chatcmpl-nonstream");

    // Wait (poll without fixed sleep flakiness) for all 4 request logs to flush and verify tokens + stream flag.
    let mut logged: Vec<(String, i64, Option<i64>, Option<i64>)> = Vec::new();
    for _ in 0..80 {
        logged = sqlx::query_as(
            "SELECT path, stream, input_tokens, output_tokens FROM request_logs ORDER BY id ASC",
        )
        .fetch_all(&h.state.db)
        .await
        .unwrap();
        if logged.len() >= 4 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(logged.len(), 4);
    assert_eq!(
        logged[0],
        ("/v1/chat/completions".into(), 1, Some(100), Some(40))
    );
    assert_eq!(logged[1], ("/v1/responses".into(), 1, Some(200), Some(55)));
    assert_eq!(logged[2], ("/v1/messages".into(), 1, Some(80), Some(30)));
    assert_eq!(
        logged[3],
        ("/v1/chat/completions".into(), 0, Some(100), Some(40))
    );

    // 7. Failover from non-streaming primary (503) to streaming fallback preserves stream=true on fallback.
    let p1_seen_stream = Arc::new(Mutex::new(Vec::<Option<bool>>::new()));
    let p2_seen_stream = Arc::new(Mutex::new(Vec::<Option<bool>>::new()));
    let p1_seen_srv = p1_seen_stream.clone();
    let p2_seen_srv = p2_seen_stream.clone();

    let failing_non_stream_url = spawn_mock_server(Router::new().route(
        "/v1/responses",
        post(move |Json(body): Json<Value>| {
            let seen = p1_seen_srv.clone();
            async move {
                seen.lock()
                    .await
                    .push(body.get("stream").and_then(Value::as_bool));
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(json!({"error": {"message": "temporarily busy"}})),
                )
                    .into_response()
            }
        }),
    ))
    .await;
    let streaming_fallback_url = spawn_mock_server(Router::new().route(
        "/v1/responses",
        post(move |Json(body): Json<Value>| {
            let seen = p2_seen_srv.clone();
            async move {
                seen.lock()
                    .await
                    .push(body.get("stream").and_then(Value::as_bool));
                (
                    [(CONTENT_TYPE, "text/event-stream")],
                    "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_native_sse\"}}\n\n",
                )
                    .into_response()
            }
        }),
    ))
    .await;

    let fail_p1 = h
        .add_provider(
            "fail-non-stream",
            &failing_non_stream_url,
            &["openai-responses"],
            "sequential",
            &["sk-fail-p1"],
            BTreeMap::new(),
            5_000,
            0,
        )
        .await;
    sqlx::query("UPDATE providers SET supports_streaming = 0 WHERE id = ?")
        .bind(fail_p1)
        .execute(&h.state.db)
        .await
        .unwrap();
    let ok_p2 = h
        .add_provider(
            "ok-stream-fallback",
            &streaming_fallback_url,
            &["openai-responses"],
            "sequential",
            &["sk-ok-p2"],
            BTreeMap::new(),
            5_000,
            0,
        )
        .await;
    h.attach_to_default_route(&[fail_p1, ok_p2]).await;

    let fo_res = h
        .app
        .clone()
        .oneshot(
            Request::post("/v1/responses")
                .header(AUTHORIZATION, format!("Bearer {gk}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"model":"gpt-6.3-astra","input":"hi","stream":true}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(fo_res.status(), StatusCode::OK);
    assert_eq!(fo_res.headers()["x-gateway-provider"], "ok-stream-fallback");
    let fo_body = axum::body::to_bytes(fo_res.into_body(), 4096)
        .await
        .unwrap();
    assert!(std::str::from_utf8(&fo_body)
        .unwrap()
        .contains("resp_native_sse"));
    assert_eq!(*p1_seen_stream.lock().await, vec![Some(false)]);
    assert_eq!(*p2_seen_stream.lock().await, vec![Some(true)]);

    // 8. Key test on a supports_streaming=false Responses provider does not retry with stream=true.
    let probe_hits = Arc::new(AtomicUsize::new(0));
    let probe_hits_srv = probe_hits.clone();
    let probe_url = spawn_mock_server(Router::new().route(
        "/v1/responses",
        post(move |Json(body): Json<Value>| {
            let hits = probe_hits_srv.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                assert_ne!(body.get("stream").and_then(Value::as_bool), Some(true));
                (
                    StatusCode::BAD_REQUEST,
                    Json(json!({"error": {"message": "stream parameter rejected"}})),
                )
                    .into_response()
            }
        }),
    ))
    .await;
    let probe_pid = h
        .add_provider(
            "no-stream-probe",
            &probe_url,
            &["openai-responses"],
            "sequential",
            &["sk-probe"],
            BTreeMap::new(),
            5_000,
            0,
        )
        .await;
    sqlx::query("UPDATE providers SET supports_streaming = 0 WHERE id = ?")
        .bind(probe_pid)
        .execute(&h.state.db)
        .await
        .unwrap();
    h.state.reload_config().await.unwrap();

    let cfg = h.state.runtime.config.load_full();
    let provider = &cfg.providers[&probe_pid];
    let key = &cfg.keys_by_provider[&probe_pid][0];
    let probe_result = h
        .state
        .upstream
        .test_key(
            provider,
            key,
            &cfg.rules,
            h.state.config.encryption_key.as_str(),
        )
        .await;
    assert!(!probe_result.ok);
    assert_eq!(probe_hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn test_per_request_balance_shortfall_keeps_key_active_and_fails_over() {
    let h = TestHarness::new(true).await;
    sqlx::query("UPDATE settings SET value = '20' WHERE key = 'retry_base_backoff_ms'")
        .execute(&h.state.db)
        .await
        .unwrap();
    h.state.reload_config().await.unwrap();

    let low_hits = Arc::new(AtomicUsize::new(0));
    let high_hits = Arc::new(AtomicUsize::new(0));
    let low_hits_srv = Arc::clone(&low_hits);
    let high_hits_srv = Arc::clone(&high_hits);

    let upstream_url = spawn_mock_server(Router::new().route(
        "/v1/responses",
        post(
            move |headers: axum::http::HeaderMap, Json(body): Json<Value>| {
                let low_hits = Arc::clone(&low_hits_srv);
                let high_hits = Arc::clone(&high_hits_srv);
                async move {
                    let auth = headers
                        .get(AUTHORIZATION)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    let input = body.get("input").and_then(Value::as_str).unwrap_or("");
                    if auth.contains("sk-low-balance") {
                        low_hits.fetch_add(1, Ordering::SeqCst);
                        if input == "large" {
                            (
                                StatusCode::PAYMENT_REQUIRED,
                                Json(json!({
                                    "error": {
                                        "message": "Insufficient balance (estimated ¥4.47, current ¥4.02); no fee was charged."
                                    }
                                })),
                            )
                                .into_response()
                        } else if input == "empty" {
                            (
                                StatusCode::PAYMENT_REQUIRED,
                                Json(json!({
                                    "error": {
                                        "message": "Insufficient balance (current ¥0.00); no fee was charged."
                                    }
                                })),
                            )
                                .into_response()
                        } else {
                            Json(json!({
                                "id": "resp_from_low",
                                "object": "response",
                                "status": "completed",
                                "output": [],
                                "usage": {"input_tokens": 10, "output_tokens": 5}
                            }))
                            .into_response()
                        }
                    } else {
                        high_hits.fetch_add(1, Ordering::SeqCst);
                        Json(json!({
                            "id": "resp_from_high",
                            "object": "response",
                            "status": "completed",
                            "output": [],
                            "usage": {"input_tokens": 70, "output_tokens": 5}
                        }))
                        .into_response()
                    }
                }
            },
        ),
    ))
    .await;

    // 1. Multi-key provider: large request fails over from sk-low-balance to sk-high-balance
    //    without marking sk-low-balance exhausted; subsequent small request still uses sk-low-balance.
    let pid_multi = h
        .add_provider(
            "infini-multi",
            &upstream_url,
            &["openai-responses"],
            "sequential",
            &["sk-low-balance", "sk-high-balance"],
            BTreeMap::new(),
            5_000,
            0,
        )
        .await;
    let route_multi = h
        .add_route("infini-multi-route", &[], 10, &[pid_multi])
        .await;
    h.add_model_price("gpt-6.3-astra").await;
    let gk_multi = h.add_gateway_key("gk-multi", Some(route_multi)).await;

    let res_large = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/responses")
                .header(AUTHORIZATION, format!("Bearer {gk_multi}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "gpt-6.3-astra", "input": "large"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_large.status(), StatusCode::OK);
    assert_eq!(res_large.headers()["x-gateway-attempts"], "2");
    let body_large = axum::body::to_bytes(res_large.into_body(), 4096)
        .await
        .unwrap();
    assert!(std::str::from_utf8(&body_large)
        .unwrap()
        .contains("resp_from_high"));

    tokio::time::sleep(Duration::from_millis(120)).await;
    let statuses: Vec<String> = sqlx::query_scalar(
        "SELECT status FROM provider_keys WHERE provider_id = ? ORDER BY priority",
    )
    .bind(pid_multi)
    .fetch_all(&h.state.db)
    .await
    .unwrap();
    assert_eq!(statuses, vec!["active", "active"]);

    let res_small = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/responses")
                .header(AUTHORIZATION, format!("Bearer {gk_multi}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "gpt-6.3-astra", "input": "small"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_small.status(), StatusCode::OK);
    assert_eq!(res_small.headers()["x-gateway-attempts"], "1");
    let body_small = axum::body::to_bytes(res_small.into_body(), 4096)
        .await
        .unwrap();
    assert!(std::str::from_utf8(&body_small)
        .unwrap()
        .contains("resp_from_low"));
    assert_eq!(low_hits.load(Ordering::SeqCst), 2);
    assert_eq!(high_hits.load(Ordering::SeqCst), 1);

    // 2. Single-key provider with no concurrent requests: returns 402 after 1 attempt (no retry loop),
    //    keeps key active so smaller requests still succeed, and still exhausts on `current ¥0.00`.
    let pid_single = h
        .add_provider(
            "infini-single",
            &upstream_url,
            &["openai-responses"],
            "sequential",
            &["sk-low-balance"],
            BTreeMap::new(),
            5_000,
            0,
        )
        .await;
    let route_single = h
        .add_route("infini-single-route", &[], 11, &[pid_single])
        .await;
    let gk_single = h.add_gateway_key("gk-single", Some(route_single)).await;

    let res_402 = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/responses")
                .header(AUTHORIZATION, format!("Bearer {gk_single}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "gpt-6.3-astra", "input": "large"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_402.status(), StatusCode::PAYMENT_REQUIRED);
    assert_eq!(res_402.headers()["x-gateway-attempts"], "1");
    let err_body = axum::body::to_bytes(res_402.into_body(), 4096)
        .await
        .unwrap();
    assert!(std::str::from_utf8(&err_body)
        .unwrap()
        .contains("estimated ¥4.47, current ¥4.02"));

    let res_small_after = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/responses")
                .header(AUTHORIZATION, format!("Bearer {gk_single}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "gpt-6.3-astra", "input": "small"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_small_after.status(), StatusCode::OK);

    // Genuinely zero-balance response still marks the key exhausted.
    let res_empty = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/responses")
                .header(AUTHORIZATION, format!("Bearer {gk_single}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "gpt-6.3-astra", "input": "empty"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_empty.status(), StatusCode::PAYMENT_REQUIRED);
    tokio::time::sleep(Duration::from_millis(120)).await;
    let status_after_empty: String =
        sqlx::query_scalar("SELECT status FROM provider_keys WHERE provider_id = ?")
            .bind(pid_single)
            .fetch_one(&h.state.db)
            .await
            .unwrap();
    assert_eq!(status_after_empty, "exhausted");
}

#[tokio::test]
async fn test_per_request_balance_shortfall_retries_while_concurrent_request_in_flight() {
    let h = TestHarness::new(true).await;
    sqlx::query("UPDATE settings SET value = '20' WHERE key = 'retry_base_backoff_ms'")
        .execute(&h.state.db)
        .await
        .unwrap();
    h.state.reload_config().await.unwrap();

    let slow_started = Arc::new(tokio::sync::Notify::new());
    let release_slow = Arc::new(tokio::sync::Notify::new());
    let prehold_active = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let second_hits = Arc::new(AtomicUsize::new(0));

    let slow_started_srv = Arc::clone(&slow_started);
    let release_slow_srv = Arc::clone(&release_slow);
    let prehold_srv = Arc::clone(&prehold_active);
    let second_hits_srv = Arc::clone(&second_hits);

    let upstream_url = spawn_mock_server(Router::new().route(
        "/v1/responses",
        post(move |Json(body): Json<Value>| {
            let slow_started = Arc::clone(&slow_started_srv);
            let release_slow = Arc::clone(&release_slow_srv);
            let prehold = Arc::clone(&prehold_srv);
            let second_hits = Arc::clone(&second_hits_srv);
            async move {
                let input = body.get("input").and_then(Value::as_str).unwrap_or("");
                if input == "slow-hold" {
                    prehold.store(true, Ordering::SeqCst);
                    slow_started.notify_one();
                    release_slow.notified().await;
                    prehold.store(false, Ordering::SeqCst);
                    Json(json!({
                        "id": "resp_slow",
                        "object": "response",
                        "status": "completed",
                        "output": [],
                        "usage": {"input_tokens": 20, "output_tokens": 5}
                    }))
                    .into_response()
                } else {
                    let hit = second_hits.fetch_add(1, Ordering::SeqCst) + 1;
                    if hit == 1 && prehold.load(Ordering::SeqCst) {
                        // Release the concurrent request right after rejecting this first attempt
                        // so the next retry sees the restored balance.
                        let release = Arc::clone(&release_slow);
                        tokio::spawn(async move {
                            tokio::time::sleep(Duration::from_millis(25)).await;
                            release.notify_one();
                        });
                    }
                    if prehold.load(Ordering::SeqCst) {
                        (
                            StatusCode::PAYMENT_REQUIRED,
                            Json(json!({
                                "error": {
                                    "message": "Insufficient balance (estimated ¥2.83, current ¥2.66); no fee was charged."
                                }
                            })),
                        )
                            .into_response()
                    } else {
                        Json(json!({
                            "id": "resp_retried_ok",
                            "object": "response",
                            "status": "completed",
                            "output": [],
                            "usage": {"input_tokens": 45, "output_tokens": 5}
                        }))
                        .into_response()
                    }
                }
            }
        }),
    ))
    .await;

    let pid = h
        .add_provider(
            "infini-concurrent",
            &upstream_url,
            &["openai-responses"],
            "sequential",
            &["sk-shared"],
            BTreeMap::new(),
            5_000,
            0,
        )
        .await;
    h.attach_to_default_route(&[pid]).await;
    let gk = h.add_gateway_key("gk-conc", None).await;

    let app1 = h.app.clone();
    let gk1 = gk.clone();
    let slow_task = tokio::spawn(async move {
        app1.oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/responses")
                .header(AUTHORIZATION, format!("Bearer {gk1}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "gpt-6.2-sol", "input": "slow-hold"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap()
    });

    slow_started.notified().await;

    let res2 = h
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/responses")
                .header(AUTHORIZATION, format!("Bearer {gk}"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"model": "gpt-6.3-astra", "input": "concurrent-second"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let res1 = slow_task.await.unwrap();

    assert_eq!(res1.status(), StatusCode::OK);
    assert_eq!(res2.status(), StatusCode::OK);
    let attempts2: usize = res2.headers()["x-gateway-attempts"]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        attempts2 >= 2,
        "expected retry after concurrent pre-hold settled, got {attempts2}"
    );
    assert!(second_hits.load(Ordering::SeqCst) >= 2);

    tokio::time::sleep(Duration::from_millis(120)).await;
    let status: String =
        sqlx::query_scalar("SELECT status FROM provider_keys WHERE provider_id = ?")
            .bind(pid)
            .fetch_one(&h.state.db)
            .await
            .unwrap();
    assert_eq!(status, "active");
}
