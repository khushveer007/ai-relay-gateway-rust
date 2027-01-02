use axum::body::{to_bytes, Body};
use axum::http::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, COOKIE, SET_COOKIE};
use axum::http::request::Builder;
use axum::http::{HeaderMap, HeaderValue, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use bytes::Bytes;
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::sync::{Mutex, Notify};
use tower::ServiceExt;

use ai_relay_gateway::background::spawn_background_services;
use ai_relay_gateway::build_router;
use ai_relay_gateway::config::AppConfig;
use ai_relay_gateway::crypto::{decrypt_secret, encrypt_secret, generate_gateway_key, hash_password, key_hint, sha256_hex};
use ai_relay_gateway::db::models::{GatewayKey, KeyStatus, ProviderKey, WireFormat};
use ai_relay_gateway::db::{
    backup_sqlite_to, cleanup_rolled_logs, export_config_bundle, import_from_legacy_sqlite, init_pool, restore_config_bundle, rollup_completed_days, rotate_encryption_key,
    ConfigBackupBundle,
};
use ai_relay_gateway::domain::runtime::CircuitState;
use ai_relay_gateway::state::AppState;
macro_rules! execute {
    ($executor:expr, $sql:expr; $($value:expr),+ $(,)?) => { sqlx::query($sql)$(.bind($value))+.execute($executor).await.unwrap() };
}
const CHAT: &str = "/v1/chat/completions";
const RESPONSES: &str = "/v1/responses";
const MESSAGES: &str = "/v1/messages";
const PENDING: &str = "Too many pending requests, please retry later";
const QUEUE_REQUEST: &str = r#"{"model":"gpt-4o","input":"test","stream":true}"#;
const RETRY_REQUEST: &str = r#"{"model":"gpt-6.3-astra","input":"hi","stream":true}"#;
struct Admin<'a> {
    h: &'a TestHarness,
    cookie: String,
    csrf: String,
}
impl Admin<'_> {
    async fn get(&self, path: &str) -> Response {
        self.h.send(Request::get(path).header(COOKIE, &self.cookie), Body::empty()).await
    }
    fn send(&self, request: Builder, body: Value) -> impl Future<Output = Response> + 'static {
        self.h.json(request.header(COOKIE, &self.cookie).header("x-csrf-token", &self.csrf), body)
    }
}
#[track_caller]
fn expect_status(response: Response, status: StatusCode) -> Response {
    assert_eq!(response.status(), status);
    response
}
#[track_caller]
fn contains_all(text: &str, expected: &[&str]) {
    for item in expected {
        assert!(text.contains(item), "missing {item}");
    }
}
#[track_caller]
fn assert_attempts(response: &Response, status: StatusCode, attempts: &str) {
    assert_eq!(response.status(), status);
    assert_eq!(response.headers()["x-gateway-attempts"], attempts);
}
async fn read_text(response: Response, limit: usize) -> String {
    let bytes = to_bytes(response.into_body(), limit).await.unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}
async fn read_sse(response: Response, limit: usize) -> String {
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response.headers()[CONTENT_TYPE].to_str().unwrap().contains("text/event-stream"));
    read_text(response, limit).await
}
async fn read_json(response: Response, limit: usize) -> Value {
    let bytes = to_bytes(response.into_body(), limit).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}
#[derive(Clone, Copy)]
struct ProviderSpec {
    formats: &'static [&'static str],
    strategy: &'static str,
    model_map: &'static [(&'static str, &'static str)],
    timeout_ms: i64,
    max_concurrency: i64,
}
const CHAT_PROVIDER: ProviderSpec = ProviderSpec { formats: &["openai-chat"], strategy: "sequential", model_map: &[], timeout_ms: 5_000, max_concurrency: 0 };
const LONG_CHAT: ProviderSpec = ProviderSpec { timeout_ms: 10_000, ..CHAT_PROVIDER };
const RESPONSES_PROVIDER: ProviderSpec = ProviderSpec { formats: &["openai-responses"], ..CHAT_PROVIDER };
const ANTHROPIC_PROVIDER: ProviderSpec = ProviderSpec { formats: &["anthropic"], ..CHAT_PROVIDER };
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
        let mut cfg = AppConfig::for_test(db_path, "test-encryption-key-material-32bytes!", pw_hash);
        cfg.allow_private_upstreams = allow_private_upstreams;
        let pool = init_pool(&cfg.database_path, 8).await.unwrap();
        let (state, log_rx) = AppState::new(cfg, pool).await.unwrap();
        let _workers = spawn_background_services(state.clone(), log_rx);
        let app = build_router(state.clone());
        Self { _dir: dir, state, app, admin_password }
    }
    fn send(&self, request: Builder, body: impl Into<Body>) -> impl Future<Output = Response> + 'static {
        let response = self.app.clone().oneshot(request.body(body.into()).unwrap());
        async move { response.await.unwrap() }
    }
    fn json(&self, request: Builder, body: impl ToString) -> impl Future<Output = Response> + 'static {
        self.send(request.header(CONTENT_TYPE, "application/json"), body.to_string())
    }
    fn relay(&self, key: &str, path: &str, body: impl ToString) -> impl Future<Output = Response> + 'static {
        let request = Request::post(path);
        let request = if path.starts_with(MESSAGES) { request.header("x-api-key", key) } else { request.header(AUTHORIZATION, format!("Bearer {key}")) };
        self.json(request, body)
    }
    async fn responses(&self, key: &str, input: &str) -> Response {
        self.relay(key, RESPONSES, json!({"model":"gpt-6.3-astra","input":input})).await
    }
    async fn models(&self, key: &str) -> Response {
        self.send(Request::get("/v1/models").header(AUTHORIZATION, format!("Bearer {key}")), Body::empty()).await
    }
    async fn login(&self) -> Admin<'_> {
        let login = expect_status(self.json(Request::post("/api/admin/login"), json!({"password": self.admin_password})).await, StatusCode::OK);
        let set_cookie = login.headers()[SET_COOKIE].to_str().unwrap();
        assert!(set_cookie.contains("HttpOnly"));
        assert!(set_cookie.contains("SameSite=Strict"));
        let cookie = set_cookie.split(';').next().unwrap().to_owned();
        let csrf = read_json(login, 4096).await["csrf_token"].as_str().unwrap().to_owned();
        Admin { h: self, cookie, csrf }
    }
    fn gateway_key(&self, raw: &str) -> GatewayKey {
        self.state.runtime.config.load().gateway_keys.get(&sha256_hex(raw)).unwrap()
    }
    async fn key_id(&self, raw: &str) -> i64 {
        sqlx::query_scalar("SELECT id FROM gateway_keys WHERE key_hash = ?").bind(sha256_hex(raw)).fetch_one(&self.state.db).await.unwrap()
    }
    async fn cap(&self, id: i64, limit: i64) {
        execute!(&self.state.db, "UPDATE gateway_keys SET spend_limit_nano_usd = ? WHERE id = ?"; limit, id);
        self.state.reload_config().await.unwrap();
    }
    async fn spend(&self, id: i64) -> (i64, i64, Option<String>) {
        sqlx::query_as("SELECT enabled, spend_total_nano_usd, disabled_reason FROM gateway_keys WHERE id = ?").bind(id).fetch_one(&self.state.db).await.unwrap()
    }
    async fn statuses(&self, provider: i64) -> Vec<String> {
        sqlx::query_scalar("SELECT status FROM provider_keys WHERE provider_id = ? ORDER BY priority").bind(provider).fetch_all(&self.state.db).await.unwrap()
    }
    async fn setting(&self, key: &str, value: &str) {
        sqlx::query("UPDATE settings SET value = ? WHERE key = ?").bind(value).bind(key).execute(&self.state.db).await.unwrap();
    }
    async fn update(&self, sql: &str, id: i64) {
        sqlx::query(sql).bind(id).execute(&self.state.db).await.unwrap();
    }
    async fn restore(&self, backup: &ConfigBackupBundle, replace: bool) {
        restore_config_bundle(&self.state.db, backup, replace).await.unwrap();
        self.state.reload_config().await.unwrap();
    }
    async fn provider(&self, name: &str, base_url: &str, keys: &[&str], spec: ProviderSpec) -> i64 {
        let model_map: BTreeMap<_, _> = spec.model_map.iter().copied().collect();
        let max_concurrency = spec.max_concurrency;
        let res = execute!(&self.state.db, "INSERT INTO providers (name, base_url, formats, key_strategy, model_map, models, timeout_ms, max_concurrency, cb_failure_threshold, enabled)
             VALUES (?, ?, ?, ?, ?, '[\"gpt-4o\",\"claude-3-7-sonnet-20250219\"]', ?, ?, 0, 1)";
            name, base_url, serde_json::to_string(spec.formats).unwrap(), spec.strategy,
            serde_json::to_string(&model_map).unwrap(), spec.timeout_ms, max_concurrency
        );
        let pid = res.last_insert_rowid();
        for (i, k) in keys.iter().enumerate() {
            let enc = encrypt_secret(k, self.state.config.encryption_key.as_str()).unwrap();
            execute!(&self.state.db, "INSERT INTO provider_keys (provider_id, alias, key_enc, key_hint, priority, max_concurrency)
                 VALUES (?, ?, ?, ?, ?, ?)";
                pid, format!("k{}", i + 1), enc, key_hint(k), i as i64, (max_concurrency > 0).then_some(max_concurrency)
            );
        }
        for model in ["gpt-4o", "claude-3-7-sonnet-20250219"] {
            execute!(&self.state.db, "INSERT OR IGNORE INTO model_prices (model, catalog_base) VALUES (?, ?)";
                model, json!({"input": 1_000_000, "output": 1_000_000}).to_string()
            );
        }
        self.state.reload_config().await.unwrap();
        pid
    }
    async fn add_model_price(&self, model: &str) {
        execute!(&self.state.db, "INSERT OR REPLACE INTO model_prices (model, catalog_base) VALUES (?, ?)";
            model, json!({"input": 1_000_000, "output": 1_000_000}).to_string()
        );
        self.state.reload_config().await.unwrap();
    }
    async fn attach_to_default_route(&self, provider_ids: &[i64]) {
        let route_id: i64 = sqlx::query_scalar("SELECT id FROM routes WHERE is_default = 1 LIMIT 1").fetch_one(&self.state.db).await.unwrap();
        sqlx::query("DELETE FROM route_providers WHERE route_id = ?").bind(route_id).execute(&self.state.db).await.unwrap();
        self.set_providers(route_id, provider_ids).await;
    }
    async fn set_providers(&self, route_id: i64, provider_ids: &[i64]) {
        for (pos, pid) in provider_ids.iter().enumerate() {
            execute!(&self.state.db, "INSERT INTO route_providers (route_id, provider_id, position) VALUES (?, ?, ?)";
                route_id, pid, pos as i64
            );
        }
        self.state.reload_config().await.unwrap();
    }
    async fn add_route(&self, name: &str, patterns: &[&str], position: i64, provider_ids: &[i64]) -> i64 {
        let res = execute!(&self.state.db, "INSERT INTO routes (name, model_patterns, is_default, position) VALUES (?, ?, 0, ?)";
            name, serde_json::to_string(patterns).unwrap(), position
        );
        let rid = res.last_insert_rowid();
        self.set_providers(rid, provider_ids).await;
        rid
    }
    async fn queue(&self, name: &str, url: &str) -> (String, ProviderKey) {
        let pid = self.provider(name, url, &["sk-test"], RESPONSES_PROVIDER).await;
        self.attach_to_default_route(&[pid]).await;
        let key = self.state.runtime.config.load().keys_by_provider[&pid][0].clone();
        let token = self.add_gateway_key(&format!("{name}-test"), None).await;
        (token, key)
    }
    async fn add_gateway_key(&self, name: &str, route_id: Option<i64>) -> String {
        let raw = generate_gateway_key();
        execute!(&self.state.db, "INSERT INTO gateway_keys (name, key_hash, key_prefix, route_id, enabled) VALUES (?, ?, ?, ?, 1)";
            name, sha256_hex(&raw), &raw[..12], route_id
        );
        self.state.reload_config().await.unwrap();
        raw
    }
}
async fn wait_until(interval_ms: u64, mut condition: impl AsyncFnMut() -> bool) -> Result<(), tokio::time::error::Elapsed> {
    tokio::time::timeout(Duration::from_secs(2), async {
        while !condition().await {
            tokio::time::sleep(Duration::from_millis(interval_ms)).await;
        }
    })
    .await
}
fn authorization(headers: &HeaderMap) -> &str {
    headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok()).unwrap_or("")
}
fn failed(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({"error":{"message":message}}))).into_response()
}
fn rate_limited(message: &str, retry_after: Option<&'static str>) -> Response {
    let mut response = failed(StatusCode::TOO_MANY_REQUESTS, message);
    if let Some(seconds) = retry_after {
        response.headers_mut().insert("retry-after", HeaderValue::from_static(seconds));
    }
    response
}
fn completed(id: &str, input_tokens: usize) -> Response {
    Json(json!({"id": id, "object": "response", "status": "completed", "output": [],
        "usage": {"input_tokens": input_tokens, "output_tokens": 5}}))
    .into_response()
}
fn sse(body: impl Into<Body>) -> Response {
    Response::builder().header(CONTENT_TYPE, "text/event-stream").body(body.into()).unwrap()
}
fn completed_stream() -> Response {
    sse(concat!(
        "event: response.created\ndata: {\"type\":\"response.created\"}\n\n",
        "event: response.completed\ndata: {\"type\":\"response.completed\",",
        "\"response\":{\"usage\":{\"input_tokens\":1,\"output_tokens\":1}}}\n\n"
    ))
}
async fn responses_server(reply: fn(usize) -> Response) -> (String, Arc<AtomicUsize>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = hits.clone();
    let router = Router::new().route(
        RESPONSES,
        post(move || {
            let hit = counter.fetch_add(1, Ordering::SeqCst);
            async move { reply(hit) }
        }),
    );
    (spawn_mock_server(router).await, hits)
}
// Capture exactly what a provider receives, including the Accept header after a stream rewrite.
async fn recording_provider(reply: fn(&str, &Value) -> Response) -> (String, Arc<Mutex<Vec<(Value, Option<String>)>>>) {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = requests.clone();
    let router = Router::new().route(
        "/v1/{*path}",
        post(move |uri: axum::http::Uri, headers: HeaderMap, Json(body): Json<Value>| {
            let seen = seen.clone();
            async move {
                let accept = headers.get(ACCEPT).map(|v| v.to_str().unwrap().to_owned());
                let response = reply(uri.path(), &body);
                seen.lock().await.push((body, accept));
                response
            }
        }),
    );
    (spawn_mock_server(router).await, requests)
}
async fn spawn_mock_server(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    format!("http://{addr}")
}
// Each scenario owns an isolated database, router and worker set. Private upstreams
// are enabled only for local fixtures. The SSRF test creates its own restricted router.
macro_rules! gateway_test {
    ($name:ident, $h:ident => $body:block) => {
        #[tokio::test]
        async fn $name() {
            let $h = TestHarness::new(true).await;
            $body
        }
    };
}

gateway_test!(test_responses_accepts_body_above_previous_default_limit, h => {
    let gateway_key = h.add_gateway_key("large-request", None).await;
    let mut request = br#"{"model":"large-request-test","input":""#.to_vec();
    request.resize(21 * 1024 * 1024 - 2, b'x');
    request.extend_from_slice(b"\"}");
    let response =
        h.send(Request::post(RESPONSES).header(AUTHORIZATION, format!("Bearer {gateway_key}")).header(CONTENT_TYPE, "application/json"), request).await;
    // The gateway reads the body and extracts the model before checking for providers.
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let error = read_json(response, 4096).await; assert!(error["error"]["message"].as_str().unwrap().contains("large-request-test"));
    let oversized = vec![b'x'; h.state.config.max_proxy_body_bytes + 1];
    let request = Request::post(RESPONSES).header(AUTHORIZATION, format!("Bearer {gateway_key}")).header(CONTENT_TYPE, "application/json");
    expect_status(h.send(request, oversized).await, StatusCode::PAYLOAD_TOO_LARGE);
});

gateway_test!(test_routing_precedence_and_unknown_field_preservation, h => {
    let make_echo = |tag: &'static str| {
        Router::new().route("/v1/{*rest}",
            post(move |body: Bytes| async move {
                let parsed: Value = serde_json::from_slice(&body).unwrap();
                Json(json!({"id": "chatcmpl-test", "provider_tag": tag, "echo_model": parsed["model"],
                    "echo_reasoning": parsed["reasoning"], "echo_custom": parsed["custom_nested"],
                    "choices": [{"message": {"role": "assistant", "content": "ok"}}],
                    "usage": {"prompt_tokens": 10, "completion_tokens": 5}}))
            }))
    };
    let url_def = spawn_mock_server(make_echo("default-prov")).await;
    let url_claude = spawn_mock_server(make_echo("claude-prov")).await;
    let url_pinned = spawn_mock_server(make_echo("pinned-prov")).await;
    let both = ProviderSpec { formats: &["openai-chat", "anthropic"], ..LONG_CHAT };
    let mapped = ProviderSpec { model_map: &[("claude-3-7-*", "claude-3-7-sonnet-20250219")], ..both };
    let p_def = h.provider("def", &url_def, &["sk-def"], both).await;
    let p_claude = h.provider("claude", &url_claude, &["sk-cl"], mapped).await;
    let p_pinned = h.provider("pinned", &url_pinned, &["sk-pin"], both).await;
    h.attach_to_default_route(&[p_def]).await;
    h.add_route("claude-route", &["claude-*"], 10, &[p_claude]).await;
    let pinned_rid = h.add_route("vip-route", &[], 20, &[p_pinned]).await;
    let auto_gk = h.add_gateway_key("auto", None).await;
    let pinned_gk = h.add_gateway_key("vip", Some(pinned_rid)).await;
    // 1. Model pattern route + model mapping + unknown field preservation
    let payload = json!({"messages": [{"role": "user", "content": "Mention \"model\":\"fake\" inside text"}],
        "model": "claude-3-7-latest", "reasoning": {"effort": "high"}, "custom_nested": {"keep_me": [1, 2, 3]}});
    let res = expect_status(h.relay(&auto_gk, CHAT, payload.clone()).await, StatusCode::OK);
    let body = read_json(res, 65536).await; assert_eq!(body["provider_tag"], "claude-prov");
    assert_eq!(body["echo_model"], "claude-3-7-sonnet-20250219");
    assert_eq!(body["echo_reasoning"]["effort"], "high");
    assert_eq!(body["echo_custom"]["keep_me"][2], 3);
    // 2. Pinned gateway key overrides model pattern route
    let res2 = h.relay(&pinned_gk, CHAT, payload).await;
    let body2 = read_json(res2, 65536).await; assert_eq!(body2["provider_tag"], "pinned-prov");
    // 3. Unmatched model falls back to default route
    let res3 = h.relay(&auto_gk, CHAT, json!({"model": "gpt-4o", "messages": []})).await;
    let body3 = read_json(res3, 65536).await; assert_eq!(body3["provider_tag"], "default-prov");
});

gateway_test!(test_gateway_key_model_mappings_select_provider_and_rewrite_model, h => {
    let first_models = Arc::new(Mutex::new(Vec::new()));
    let second_models = Arc::new(Mutex::new(Vec::new()));
    let make_echo = |tag: &'static str, models: Arc<Mutex<Vec<String>>>| {
        Router::new().route(CHAT,
            post(move |Json(body): Json<Value>| {
                let models = models.clone();
                async move {
                    models.lock().await.push(body["model"].as_str().unwrap_or_default().to_string());
                    Json(json!({"provider_tag": tag, "model": body["model"], "usage": {"prompt_tokens": 1, "completion_tokens": 1}}))
                }
            }))
    };
    let first_url = spawn_mock_server(make_echo("first", first_models.clone())).await;
    let second_url = spawn_mock_server(make_echo("second", second_models.clone())).await;
    let first_provider = h.provider("model-first", &first_url, &["sk-first"], LONG_CHAT).await;
    let second_provider = h.provider("model-second", &second_url, &["sk-second"], LONG_CHAT).await;
    h.attach_to_default_route(&[first_provider]).await;
    h.add_model_price("gpt-6.1-sol").await;
    h.add_model_price("gpt-6.3-astra").await;
    let gateway_key = h.add_gateway_key("model-map", None).await;
    let model_map = json!({"gpt-6-luna": {"provider_id": first_provider, "model": "gpt-6.1-sol"},
        "gpt-6.2-sol": {"provider_id": first_provider, "model": "gpt-6.1-sol"},
        "gpt-6.3-astra": {"provider_id": second_provider, "model": "gpt-6.3-astra"},
        "gpt-6-legacy-*": {"provider_id": first_provider, "model": "gpt-6.1-sol"}});
    execute!(&h.state.db, "UPDATE gateway_keys SET model_map = ? WHERE key_hash = ?";
        model_map.to_string(), sha256_hex(&gateway_key)
    );
    h.state.reload_config().await.unwrap();
    for (client_model, expected_provider, expected_model) in [
        ("gpt-6-luna", "first", "gpt-6.1-sol"), ("gpt-6.2-sol", "first", "gpt-6.1-sol"), ("gpt-6.3-astra", "second", "gpt-6.3-astra"),
        ("gpt-6-legacy-preview", "first", "gpt-6.1-sol"),
    ] {
        let response = expect_status(h.relay(&gateway_key, CHAT, json!({"model": client_model})).await, StatusCode::OK);
        let body = read_json(response, 65536).await; assert_eq!(body["provider_tag"], expected_provider);
        assert_eq!(body["model"], expected_model);
    }
    assert_eq!(*first_models.lock().await, vec!["gpt-6.1-sol", "gpt-6.1-sol", "gpt-6.1-sol"]);
    assert_eq!(*second_models.lock().await, vec!["gpt-6.3-astra"]);
    let models = h.models(&gateway_key).await;
    let body = read_json(models, 65536).await;
    let exposed: Vec<&str> = body["data"].as_array().unwrap().iter().filter_map(|model| model["id"].as_str()).collect();
    assert!(exposed.contains(&"gpt-6-luna")); assert!(exposed.contains(&"gpt-6.3-astra"));
    let backup = export_config_bundle(&h.state.db).await.unwrap();
    assert_eq!(backup.gateway_keys[0].model_map["gpt-6.3-astra"].provider_name, "model-second");
    h.restore(&backup, true).await;
    let restored = h.gateway_key(&gateway_key).model_map["gpt-6.3-astra"].provider_id;
    assert_eq!(h.state.runtime.config.load().providers[&restored].name, "model-second");
});

#[tokio::test]
async fn spend_cap_upgrade_counts_rolled_and_unrolled_charges_once() {
    let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::raw_sql(include_str!("../migrations/0001_init.sql")).execute(&db).await.unwrap();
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
    // One rolled row has expired, another is retained. A late log arrived for the already rolled day, beyond the progress cursor.
    sqlx::raw_sql(
        "DELETE FROM request_logs WHERE id = 1;
         INSERT INTO request_logs (ts, gateway_key_id, cost_nano_usd) VALUES (5, 1, 4);",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!("../migrations/0008_gateway_key_spend_caps.sql")).execute(&db).await.unwrap();
    let rows: Vec<(i64, Option<i64>, bool, Option<String>)> = sqlx::query_as(
        "SELECT spend_total_nano_usd, spend_limit_nano_usd, enabled, disabled_reason
         FROM gateway_keys ORDER BY id",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(rows, vec![(154, None, true, None), (7, None, false, Some("manual".into()))]);
    // Migration 0009 unlocks uncapped keys stuck in unknown_cost while keeping capped unknown_cost keys and manually disabled keys untouched.
    sqlx::raw_sql(
        "INSERT INTO gateway_keys (name, key_hash, key_prefix, spend_limit_nano_usd, enabled, disabled_reason)
             VALUES ('uncapped-stuck', 'c', 'c', NULL, 0, 'unknown_cost'),
                    ('capped-unknown', 'd', 'd', 500, 0, 'unknown_cost');",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!("../migrations/0009_unlock_uncapped_unknown_cost_keys.sql")).execute(&db).await.unwrap();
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
            ("capped-unknown".into(), Some(500), false, Some("unknown_cost".into())),
        ]
    );
}

gateway_test!(spend_cap_allows_in_flight_completion_across_restore, h => {
    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let (arrived, resume) = (started.clone(), release.clone());
    let upstream = Router::new().route(CHAT,
        post(move |Json(body): Json<Value>| {
            let (arrived, resume) = (arrived.clone(), resume.clone());
            async move {
                if body["wait"] == true {
                    arrived.notify_one();
                    resume.notified().await;
                }
                Json(json!({"choices": [], "usage":{"prompt_tokens":1, "completion_tokens":1}}))
            }
        }));
    let url = spawn_mock_server(upstream).await;
    let pid = h.provider("overlap", &url, &["sk-overlap"], LONG_CHAT).await;
    h.attach_to_default_route(&[pid]).await;
    let key = h.add_gateway_key("limited", None).await;
    let other = h.add_gateway_key("other", None).await;
    let hash = sha256_hex(&key);
    h.cap(h.key_id(&key).await, 2000).await;
    let backup = export_config_bundle(&h.state.db).await.unwrap();
    let send = |token: &str, wait: bool| h.relay(token, CHAT, json!({"model":"gpt-4o", "wait":wait}));
    let in_flight = tokio::spawn(send(&key, true));
    tokio::time::timeout(Duration::from_secs(5), started.notified()).await.unwrap();
    assert_eq!(send(&key, false).await.status(), StatusCode::OK); assert_eq!(send(&key, false).await.status(), StatusCode::FORBIDDEN);
    assert_eq!(send(&other, false).await.status(), StatusCode::OK);
    // Restoring an older bundle must neither undo the crossing charge nor change the identity held by the request that is still running.
    h.restore(&backup, true).await;
    assert_eq!(send(&key, false).await.status(), StatusCode::FORBIDDEN);
    release.notify_one();
    assert_eq!(in_flight.await.unwrap().status(), StatusCode::OK);
    let saved: (i64, i64, String) = sqlx::query_as("SELECT spend_total_nano_usd, spend_limit_nano_usd, disabled_reason
         FROM gateway_keys WHERE key_hash = ?").bind(hash).fetch_one(&h.state.db).await.unwrap();
    assert_eq!(saved, (4000, 2000, "spend_limit".into()));
});

gateway_test!(test_gateway_key_spend_cap_and_unknown_cost_locks, h => {
    let upstream = Router::new().route(CHAT,
        post(|Json(body): Json<Value>| async move {
            let mut response = json!({"choices": [{"message": {"role": "assistant", "content": "ok"}}]});
            if body["model"] == "gpt-4o" { response["usage"] = json!({"prompt_tokens": 1000, "completion_tokens": 0}); }
            Json(response)
        }));
    let upstream_url = spawn_mock_server(upstream).await;
    let provider_id = h.provider("spend-caps", &upstream_url, &["sk-spend"], LONG_CHAT).await;
    h.attach_to_default_route(&[provider_id]).await;
    let capped_key = h.add_gateway_key("capped", None).await;
    let capped_id = h.key_id(&capped_key).await;
    h.cap(capped_id, 500_000).await;
    let send = |key: &str, model: &str| h.relay(key, CHAT, json!({"model": model}));
    let snapshot = h.state.runtime.config.load_full();
    expect_status(send(&capped_key, "gpt-4o").await, StatusCode::OK);
    assert!(Arc::ptr_eq(&snapshot, &h.state.runtime.config.load_full()), "a charge must not replace the routing and pricing snapshot");
    let stopped = snapshot.gateway_keys.get(&sha256_hex(&capped_key)).unwrap(); assert_eq!(stopped.spend_total_nano_usd, 1_000_000);
    assert_eq!(stopped.disabled_reason.as_deref(), Some("spend_limit"));
    let blocked = expect_status(send(&capped_key, "gpt-4o").await, StatusCode::FORBIDDEN);
    let blocked_body = read_json(blocked, 4096).await; assert_eq!(blocked_body["error"]["code"], "spending_limit_reached");
    assert_eq!(h.spend(capped_id).await, (0, 1_000_000, Some("spend_limit".into())));
    // An uncapped key is never locked on unknown cost.
    let uncapped_unknown_key = h.add_gateway_key("uncapped-unknown-cost", None).await;
    expect_status(send(&uncapped_unknown_key, "unpriced-model").await, StatusCode::OK);
    expect_status(send(&uncapped_unknown_key, "unpriced-model").await, StatusCode::OK);
    let uncapped_state = h.gateway_key(&uncapped_unknown_key); assert!(uncapped_state.enabled);
    assert_eq!(uncapped_state.disabled_reason, None);
    // A capped key locks on a completed 2xx response with unresolvable cost.
    let unknown_key = h.add_gateway_key("capped-unknown-cost", None).await;
    h.cap(h.key_id(&unknown_key).await, 500_000).await;
    expect_status(send(&unknown_key, "unpriced-model").await, StatusCode::OK);
    let unknown_blocked = expect_status(send(&unknown_key, "unpriced-model").await, StatusCode::FORBIDDEN);
    let unknown_body = read_json(unknown_blocked, 4096).await; assert_eq!(unknown_body["error"]["code"], "spend_unknown");
});

gateway_test!(test_priced_failover_and_completed_stream_disconnect_do_not_lock_capped_key, h => {
    h.add_model_price("gpt-6.3-astra").await;
    let chat_hits = Arc::new(AtomicUsize::new(0));
    let chat_hits_upstream = Arc::clone(&chat_hits);
    let responses_hits = Arc::new(AtomicUsize::new(0));
    let responses_hits_upstream = Arc::clone(&responses_hits);
    let pre_header_started = Arc::new(Notify::new());
    let pre_header_started_upstream = Arc::clone(&pre_header_started);
    let upstream = Router::new().route(CHAT,
            post(move |Json(body): Json<Value>| {
                let hits = Arc::clone(&chat_hits_upstream);
                let started = Arc::clone(&pre_header_started_upstream);
                async move {
                    if body["mode"] == "all_fail" { return (StatusCode::BAD_GATEWAY, "provider outage").into_response(); }
                    if body["mode"] == "stall_before_headers" {
                        started.notify_one();
                        tokio::time::sleep(Duration::from_secs(30)).await;
                        return StatusCode::OK.into_response();
                    }
                    if hits.fetch_add(1, Ordering::SeqCst) == 0 {
                        (StatusCode::BAD_GATEWAY, "upstream timed out after dispatch").into_response()
                    } else {
                        Json(json!({"choices": [{"message": {"role": "assistant", "content": "ok"}}],
                            "usage": {"prompt_tokens": 1, "completion_tokens": 1}})).into_response()
                    }
                }
            })).route(RESPONSES,
            post(move || {
                let hits = Arc::clone(&responses_hits_upstream);
                async move {
                    let hit = hits.fetch_add(1, Ordering::SeqCst);
                    if hit == 0 { return (StatusCode::BAD_GATEWAY, "temporary upstream 502").into_response(); }
                    // Emit response.completed with final usage and then hold the socket open so the client closes after reading response.completed.
                    let stream = async_stream::stream! {
                        yield Ok::<Bytes, std::io::Error>(Bytes::from_static(b"event: response.created\ndata: {\"type\":\"response.created\"}\n\n"));
                        yield Ok(Bytes::from_static(
                            b"event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":10,\"output_tokens\":5}}}\n\n",
                        ));
                        if hit == 1 { tokio::time::sleep(Duration::from_secs(30)).await; }
                    };
                    sse(Body::from_stream(stream))
                }
            }));
    let upstream_url = spawn_mock_server(upstream).await;
    let provider_id = h.provider("priced-failover-spend", &upstream_url, &["sk-retry-spend"],
            ProviderSpec { formats: &["openai-chat", "openai-responses"], timeout_ms: 10_000, ..CHAT_PROVIDER }).await;
    h.attach_to_default_route(&[provider_id]).await;
    let gateway_key = h.add_gateway_key("capped-failover", None).await;
    let key_id = h.key_id(&gateway_key).await;
    h.cap(key_id, 1_000_000).await;
    // 1. Failover after a 502 that succeeds with known cost charges spend and keeps the key enabled.
    expect_status(h.relay(&gateway_key, CHAT, json!({"model": "gpt-4o"})).await, StatusCode::OK);
    assert_eq!(h.spend(key_id).await, (1, 2_000, None));
    // 2. Streaming /v1/responses failover after 502 where client disconnects right after receiving
    //    response.completed still records the exact cost and keeps the capped key enabled.
    let sse_res = expect_status(h.relay(&gateway_key, RESPONSES, json!({"model": "gpt-6.3-astra", "input": "hi", "stream": true})).await, StatusCode::OK);
    let mut sse_body = sse_res.into_body().into_data_stream();
    let mut seen = String::new();
    while let Some(chunk) = sse_body.next().await {
        seen.push_str(std::str::from_utf8(&chunk.unwrap()).unwrap());
        if seen.contains("response.completed") { break; }
    }
    drop(sse_body);
    wait_until(20, async || h.spend(key_id).await.1 == 17_000).await.expect("completed stream usage should be persisted");
    assert_eq!(h.spend(key_id).await, (1, 17_000, None));
    // 3. Subsequent request on the same capped key is accepted.
    let follow_up = expect_status(h.relay(&gateway_key, RESPONSES, json!({"model": "gpt-6.3-astra", "input": "next", "stream": true})).await, StatusCode::OK);
    let _ = to_bytes(follow_up.into_body(), 4096).await.unwrap();
    // 4. An upstream 502 outage where all attempts fail does not lock the capped key.
    expect_status(h.relay(&gateway_key, CHAT, json!({"model": "gpt-4o", "mode": "all_fail"})).await, StatusCode::BAD_GATEWAY);
    // 5. Client cancellation before receiving response headers does not lock the capped key.
    let cancelled_req = tokio::spawn(h.relay(&gateway_key, CHAT, json!({"model": "gpt-4o", "mode": "stall_before_headers"})));
    tokio::time::timeout(Duration::from_secs(2), pre_header_started.notified()).await.unwrap();
    cancelled_req.abort();
    let _ = cancelled_req.await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    expect_status(h.relay(&gateway_key, CHAT, json!({"model": "gpt-4o"})).await, StatusCode::OK);
});

gateway_test!(test_image_generation_and_multipart_edit_forwarding, h => {
    let captured = Arc::new(Mutex::new(Vec::<(String, Vec<u8>)>::new()));
    let captured_upstream = captured.clone();
    let upstream = Router::new().route("/v1/{*rest}",
        post(move |req: Request<Body>| {
            let captured = captured_upstream.clone();
            async move {
                let path = req.uri().path().to_string();
                let body = to_bytes(req.into_body(), 1_000_000).await.unwrap().to_vec();
                captured.lock().await.push((path, body));
                Json(json!({"data": [{"url": "https://images.example/result.png"}]}))
            }
        }));
    let upstream_url = spawn_mock_server(upstream).await;
    let provider_id = h.provider("images", &upstream_url, &["sk-image"],
            ProviderSpec {
                formats: &["openai-image-generation", "openai-image-edit"],
                model_map: &[("image-client", "image-upstream"), ("edit-client", "edit-upstream")], timeout_ms: 10_000,
                ..CHAT_PROVIDER
            }).await;
    h.attach_to_default_route(&[provider_id]).await;
    let gateway_key = h.add_gateway_key("images", None).await;
    let generated = expect_status(h.relay(&gateway_key, "/v1/images/generations", json!({"model":"image-client","prompt":"a tree"})).await, StatusCode::OK);
    let generated_response = read_json(generated, 65536).await; assert_eq!(generated_response["data"][0]["url"], "https://images.example/result.png");
    let boundary = "image-boundary";
    let multipart = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"source.png\"\r\nContent-Type: image/png\r\n\r\nPNGDATA\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"prompt\"\r\n\r\nmake it blue\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nedit-client\r\n--{boundary}--\r\n"
    );
    expect_status(h.send(Request::post("/v1/images/edits").header(AUTHORIZATION, format!("Bearer {gateway_key}"))
                .header(CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}")), multipart).await, StatusCode::OK);
    let calls = captured.lock().await; assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "/v1/images/generations");
    let generation: Value = serde_json::from_slice(&calls[0].1).unwrap(); assert_eq!(generation["model"], "image-upstream");
    assert_eq!(calls[1].0, "/v1/images/edits");
    let edit_body = String::from_utf8_lossy(&calls[1].1);
    contains_all(&edit_body, &["PNGDATA", "make it blue", "edit-upstream"]);
});

gateway_test!(test_key_rotation_failover_and_client_error_no_retry, h => {
    let p1_hits = Arc::new(AtomicUsize::new(0));
    let p1_hits_clone = Arc::clone(&p1_hits);
    let p1_router = Router::new().route(CHAT,
        post(move |headers: HeaderMap| {
            let hits = Arc::clone(&p1_hits_clone);
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                let auth = authorization(&headers);
                if auth.contains("sk-exhausted") { return failed(StatusCode::PAYMENT_REQUIRED, "insufficient_quota"); }
                if auth.contains("sk-invalid") { return failed(StatusCode::UNAUTHORIZED, "invalid API key"); }
                if auth.contains("sk-ratelimit") { return rate_limited("slow down", Some("120")); }
                if auth.contains("sk-badreq") { return failed(StatusCode::BAD_REQUEST, "invalid temperature value"); }
                (StatusCode::INTERNAL_SERVER_ERROR, "boom").into_response()
            }
        }));
    let p2_router = Router::new().route(CHAT,
        post(|| async {
            Json(json!({"id": "ok-from-p2", "choices": [{"message": {"content": "hello"}}],
                "usage": {"prompt_tokens": 5, "completion_tokens": 3}}))
        }));
    let url1 = spawn_mock_server(p1_router).await;
    let url2 = spawn_mock_server(p2_router).await;
    let p1 = h.provider("p1", &url1, &["sk-exhausted", "sk-invalid", "sk-ratelimit"], CHAT_PROVIDER).await;
    let p2 = h.provider("p2", &url2, &["sk-good"], CHAT_PROVIDER).await;
    h.attach_to_default_route(&[p1, p2]).await;
    let gk = h.add_gateway_key("k1", None).await;
    let res = expect_status(h.relay(&gk, CHAT, json!({"model": "gpt-4o", "messages": []})).await, StatusCode::OK);
    assert_eq!(res.headers()["x-gateway-provider"], "p2");
    assert_eq!(res.headers()["x-gateway-attempts"], "4");
    assert_eq!(p1_hits.load(Ordering::SeqCst), 3);
    wait_until(10, async || h.statuses(p1).await == ["exhausted", "invalid", "active"]).await.unwrap();
    h.state.reload_config().await.unwrap();
    let cfg = h.state.runtime.config.load_full();
    let invalid = &cfg.keys_by_provider[&p1][1];
    assert_eq!(invalid.status_code, Some(401));
    assert!(!h.state.runtime.key_runtime(invalid).is_usable(0));
    // Now test that CLIENT_ERROR (400) is NEVER retried
    let p_bad = h.provider("p-bad", &url1, &["sk-badreq", "sk-unused"], CHAT_PROVIDER).await;
    h.attach_to_default_route(&[p_bad, p2]).await;
    let res_bad = expect_status(h.relay(&gk, CHAT, json!({"model": "gpt-4o", "messages": []})).await, StatusCode::BAD_REQUEST);
    assert_eq!(res_bad.headers().get("x-gateway-attempts").unwrap(), "1");
    let after_rejection = h.gateway_key(&gk); assert!(after_rejection.enabled);
    assert_eq!(after_rejection.spend_total_nano_usd, 8_000);
});

gateway_test!(concurrency_quota_429_rotates_keys_without_exhausting_them, h => {
    const BUSY: &str = "当前线路类型的普通并发保留额度已用尽，请稍后重试 (request id: example)";
    const BUSY_EN: &str = "The normal concurrency reserve quota for the current line type has been exhausted. Please try again later.";
    let url = spawn_mock_server(Router::new().route(RESPONSES, post(|headers: HeaderMap, Json(body): Json<Value>| async move {
        let first = authorization(&headers) == "Bearer first";
        match (first, body["input"].as_str().unwrap()) {
            (true, "fallback" | "busy") => rate_limited(BUSY, None),
            (false, "busy") => rate_limited(BUSY_EN, Some("120")),
            (true, "empty") => rate_limited("insufficient_quota", None),
            _ => completed(if first { "first" } else { "second" }, 1),
        }
    }))).await;
    h.setting("retry_base_backoff_ms", "20").await;
    h.setting("max_attempts", "2").await;
    let pid = h.provider("pool", &url, &["first", "second"], ProviderSpec { max_concurrency: 1, ..RESPONSES_PROVIDER }).await;
    h.attach_to_default_route(&[pid]).await;
    let key = h.add_gateway_key("pool", None).await;
    let fallback = h.responses(&key, "fallback").await;
    assert_attempts(&fallback, StatusCode::OK, "2");
    assert_eq!(read_json(fallback, 1024).await["id"], "second");
    let action: String = sqlx::query_scalar("SELECT json_extract(attempts, '$[0].action') FROM request_logs").fetch_one(&h.state.db).await.unwrap();
    assert_eq!(action, "RATE_LIMITED");
    let busy = h.responses(&key, "busy").await;
    assert_attempts(&busy, StatusCode::TOO_MANY_REQUESTS, "2");
    assert_eq!(busy.headers()["retry-after"], "120");
    assert_eq!(h.statuses(pid).await, ["active", "active"]);
    assert_eq!(read_json(h.responses(&key, "retry").await, 1024).await["id"], "first");
    assert_eq!(read_json(h.responses(&key, "empty").await, 1024).await["id"], "second");
    wait_until(10, async || h.statuses(pid).await == ["exhausted", "active"]).await.unwrap();
});

gateway_test!(responses_stateful_continuations_stay_on_origin_while_stateless_fail_over_across_keys, h => {
    const BUSY: &str = "The normal concurrency reserve quota for the current line type has been exhausted. Please try again later.";
    let stateful_followup_hits = Arc::new(AtomicUsize::new(0));
    let stateless_first_hits = Arc::new(AtomicUsize::new(0));
    let stateless_second_hits = Arc::new(AtomicUsize::new(0));
    let stateful_second_hits = Arc::new(AtomicUsize::new(0));
    let stateful_hits = stateful_followup_hits.clone();
    let s_first = stateless_first_hits.clone();
    let s_second = stateless_second_hits.clone();
    let st_second = stateful_second_hits.clone();
    let valid_fernet = format!("gAAAAABr{}", "A".repeat(120));
    let fernet_in_srv = valid_fernet.clone();
    let url = spawn_mock_server(Router::new().route(RESPONSES, post(move |headers: HeaderMap, Json(body): Json<Value>| {
        let first = authorization(&headers) == "Bearer first";
        let stateful_hits = stateful_hits.clone();
        let s_first = s_first.clone();
        let s_second = s_second.clone();
        let st_second = st_second.clone();
        let fernet = fernet_in_srv.clone();
        async move {
            let carries_stateless_context = body["input"].as_array().is_some_and(|items| {
                items.iter().any(|item| item["encrypted_content"] == fernet)
            });
            if body["previous_response_id"] == "resp-from-first" {
                if first {
                    if stateful_hits.fetch_add(1, Ordering::SeqCst) == 0 { rate_limited(BUSY, None) }
                    else { completed("resp-stateful-next", 1) }
                } else {
                    st_second.fetch_add(1, Ordering::SeqCst);
                    failed(StatusCode::NOT_FOUND, "previous response not found")
                }
            } else if carries_stateless_context {
                if first {
                    if s_first.fetch_add(1, Ordering::SeqCst) == 0 { rate_limited(BUSY, None) }
                    else { completed("resp-stateless-first", 1) }
                } else {
                    s_second.fetch_add(1, Ordering::SeqCst);
                    completed("resp-stateless-second", 1)
                }
            } else if first {
                sse(Body::from(format!(concat!(
                    "event: response.created\ndata: {{\"type\":\"response.created\",\"response\":{{\"id\":\"resp-from-first\"}}}}\n\n",
                    "event: response.output_item.done\ndata: {{\"type\":\"response.output_item.done\",\"item\":{{\"id\":\"rs_1\",\"type\":\"reasoning\",\"encrypted_content\":\"{}\"}}}}\n\n",
                    "event: response.completed\ndata: {{\"type\":\"response.completed\",\"response\":{{\"id\":\"resp-from-first\",\"usage\":{{\"input_tokens\":1,\"output_tokens\":1}}}}}}\n\n"
                ), fernet)))
            } else {
                completed("resp-from-second", 1)
            }
        }
    }))).await;
    h.setting("retry_base_backoff_ms", "20").await;
    h.setting("max_attempts", "2").await;
    let pid = h.provider("pool", &url, &["first", "second"], ProviderSpec { max_concurrency: 1, ..RESPONSES_PROVIDER }).await;
    h.attach_to_default_route(&[pid]).await;
    let key = h.add_gateway_key("pool", None).await;
    let first_response = h.relay(&key, RESPONSES, json!({"model":"gpt-6.3-astra","input":"start","stream":true})).await;
    assert!(read_sse(first_response, 4096).await.contains("resp-from-first"));

    // Stateful previous_response_id stays hard-pinned to its originating key during transient 429.
    let stateful = h.relay(&key, RESPONSES, json!({
        "model": "gpt-6.3-astra",
        "previous_response_id": "resp-from-first",
        "input": "continue",
        "tools": [{"type": "function", "name": "close_agent", "parameters": {"type": "object", "properties": {"id": {"type": "string"}}}}]
    })).await;
    assert_attempts(&stateful, StatusCode::OK, "2");
    assert_eq!(read_json(stateful, 1024).await["id"], "resp-stateful-next");
    assert_eq!(stateful_followup_hits.load(Ordering::SeqCst), 2);
    assert_eq!(stateful_second_hits.load(Ordering::SeqCst), 0);

    // Stateless encrypted reasoning prefers its originating key first, then fails over to the second key on 429.
    let stateless = h.relay(&key, RESPONSES, json!({
        "model": "gpt-6.3-astra",
        "store": false,
        "input": [{"type": "reasoning", "id": "rs_1", "encrypted_content": valid_fernet}]
    })).await;
    assert_attempts(&stateless, StatusCode::OK, "2");
    assert_eq!(read_json(stateless, 1024).await["id"], "resp-stateless-second");
    assert_eq!(stateless_first_hits.load(Ordering::SeqCst), 1);
    assert_eq!(stateless_second_hits.load(Ordering::SeqCst), 1);

    // When the originating key's concurrency slot is busy, a stateless continuation still uses the free second key.
    let first_rt = h.state.runtime.key_runtime(&h.state.runtime.config.load().keys_by_provider[&pid][0]);
    let _occupied = first_rt.try_acquire(1).unwrap();
    let concurrent = h.relay(&key, RESPONSES, json!({
        "model": "gpt-6.3-astra",
        "store": false,
        "input": [{"type": "reasoning", "id": "rs_1", "encrypted_content": valid_fernet}]
    })).await;
    assert_attempts(&concurrent, StatusCode::OK, "1");
    assert_eq!(read_json(concurrent, 1024).await["id"], "resp-stateless-second");
    drop(_occupied);
    // Stateful item_reference is also hard-pinned to its originating key.
    let item_ref = h.relay(&key, RESPONSES, json!({
        "model": "gpt-6.3-astra",
        "input": [{"type": "item_reference", "id": "rs_1"}]
    })).await;
    assert_attempts(&item_ref, StatusCode::OK, "1");
    assert_eq!(stateful_second_hits.load(Ordering::SeqCst), 0);
});

gateway_test!(responses_busy_origin_leaves_second_slot_for_independent_requests, h => {
    let url = spawn_mock_server(Router::new().route(RESPONSES, post(|headers: HeaderMap| async move {
        completed(if authorization(&headers) == "Bearer first" { "one" } else { "two" }, 1)
    }))).await;
    let pid = h.provider("pool", &url, &["first", "second"], ProviderSpec { max_concurrency: 1, ..RESPONSES_PROVIDER }).await;
    h.attach_to_default_route(&[pid]).await;
    let key = h.add_gateway_key("pool", None).await;
    assert_eq!(read_json(h.responses(&key, "start").await, 1024).await["id"], "one");
    let first = h.state.runtime.key_runtime(&h.state.runtime.config.load().keys_by_provider[&pid][0]);
    let occupied = first.try_acquire(1).unwrap();
    let followup = || h.relay(&key, RESPONSES, json!({"model":"gpt-6.3-astra","previous_response_id":"one","input":"next"}));
    assert_attempts(&followup().await, StatusCode::TOO_MANY_REQUESTS, "0");
    assert_eq!(read_json(h.responses(&key, "fresh").await, 1024).await["id"], "two");
    let (resumed, ()) = tokio::join!(biased; followup(), async { drop(occupied) });
    assert_eq!(read_json(resumed, 1024).await["id"], "one");
    let _occupied = first.try_acquire(1).unwrap();
    let (disabled, ()) = tokio::join!(biased; followup(), async {
        h.update("UPDATE provider_keys SET status='disabled' WHERE provider_id=? AND priority=0", pid).await;
        h.state.reload_config().await.unwrap();
    });
    assert_eq!(disabled.status(), StatusCode::CONFLICT);
});

gateway_test!(responses_exhausted_origin_stops_stateful_continuations_and_fails_over_stateless, h => {
    let hits = Arc::new(AtomicUsize::new(0));
    let calls = hits.clone();
    let valid_fernet = format!("gAAAAABr{}", "Z".repeat(120));
    let fernet_in_srv = valid_fernet.clone();
    let url = spawn_mock_server(Router::new().route(RESPONSES, post(move |headers: HeaderMap, Json(body): Json<Value>| {
        calls.fetch_add(1, Ordering::SeqCst);
        let fernet = fernet_in_srv.clone();
        async move {
            if authorization(&headers) == "Bearer second" {
                return completed("second-key-ok", 1);
            }
            if body["input"] == "start" {
                return Json(json!({"id":"origin","output":[{"id":"rs_origin","type":"reasoning","encrypted_content":fernet}],
                    "usage":{"input_tokens":1,"output_tokens":1}})).into_response();
            }
            failed(StatusCode::PAYMENT_REQUIRED, "insufficient_quota")
        }
    }))).await;
    let pid = h.provider("pool", &url, &["first", "second"], ProviderSpec { max_concurrency: 1, ..RESPONSES_PROVIDER }).await;
    h.attach_to_default_route(&[pid]).await;
    let key = h.add_gateway_key("pool", None).await;
    assert_eq!(read_json(h.responses(&key, "start").await, 1024).await["id"], "origin");
    let stateful_cont = json!({"model":"gpt-6.3-astra","previous_response_id":"origin","input":"next"});
    let exhausted = h.relay(&key, RESPONSES, &stateful_cont).await;
    assert_attempts(&exhausted, StatusCode::PAYMENT_REQUIRED, "1");
    let unavailable = h.relay(&key, RESPONSES, &stateful_cont).await;
    assert_eq!(unavailable.status(), StatusCode::CONFLICT);
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    // Stateful continuations whose stored IDs left the affinity cache while an accompanying
    // stateless token remains cached must still stay Required instead of failing over to another key.
    let evicted_prev = json!({
        "model": "gpt-6.3-astra",
        "previous_response_id": "origin-evicted",
        "input": [{"type": "reasoning", "id": "rs_origin", "encrypted_content": valid_fernet}]
    });
    assert_eq!(h.relay(&key, RESPONSES, &evicted_prev).await.status(), StatusCode::CONFLICT);
    let evicted_ref = json!({
        "model": "gpt-6.3-astra",
        "input": [
            {"type": "item_reference", "id": "item-evicted"},
            {"type": "reasoning", "id": "rs_origin", "encrypted_content": valid_fernet}
        ]
    });
    assert_eq!(h.relay(&key, RESPONSES, &evicted_ref).await.status(), StatusCode::CONFLICT);
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    // Stateless continuation with encrypted reasoning fails over cleanly to the healthy second key.
    let stateless_cont = json!({"model":"gpt-6.3-astra","store":false,"input":[{"type":"reasoning","id":"rs_origin","encrypted_content":valid_fernet}]});
    let recovered = h.relay(&key, RESPONSES, &stateless_cont).await;
    assert_attempts(&recovered, StatusCode::OK, "1");
    assert_eq!(read_json(recovered, 1024).await["id"], "second-key-ok");
});

gateway_test!(responses_normalizes_plaintext_encrypted_content_and_preserves_valid_ciphertext, h => {
    let valid_fernet = format!("gAAAAABr{}", "Q".repeat(120));
    let expected_fernet = valid_fernet.clone();
    let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
    let seen_srv = seen.clone();
    let url = spawn_mock_server(Router::new().route(RESPONSES, post(move |Json(body): Json<Value>| {
        let seen_srv = seen_srv.clone();
        let expected_fernet = expected_fernet.clone();
        async move {
            // Strict upstream: reject any encrypted_content part that does not look like ciphertext.
            for item in body["input"].as_array().into_iter().flatten() {
                let parts = item.get("content").or_else(|| item.get("output")).and_then(Value::as_array);
                for part in parts.into_iter().flatten() {
                    if part["type"] == "encrypted_content" {
                        let val = part["encrypted_content"].as_str().or_else(|| part["data"].as_str()).unwrap_or("");
                        if val != expected_fernet {
                            return failed(StatusCode::BAD_REQUEST, "Encrypted function output content could not be decrypted or decoded.");
                        }
                    }
                }
            }
            seen_srv.lock().await.push(body);
            completed("resp-sanitized-ok", 1)
        }
    }))).await;
    let pid = h.provider("strict-responses", &url, &["first"], RESPONSES_PROVIDER).await;
    h.attach_to_default_route(&[pid]).await;
    let key = h.add_gateway_key("strict", None).await;
    let res = h.relay(&key, RESPONSES, json!({
        "model": "gpt-6.3-astra",
        "store": false,
        "input": [
            {"type": "reasoning", "id": "rs_1", "encrypted_content": valid_fernet},
            {
                "type": "agent_message",
                "id": "amsg_plain",
                "author": "/root/phase15_review",
                "recipient": "/root",
                "content": [
                    {"type": "input_text", "text": "Payload:\n"},
                    {"type": "encrypted_content", "encrypted_content": "Review finding (block before Phase 15 report/run): plain text"}
                ]
            },
            {
                "type": "agent_message",
                "id": "amsg_valid",
                "content": [
                    {"type": "encrypted_content", "encrypted_content": valid_fernet}
                ]
            },
            {
                "type": "custom_tool_call_output",
                "call_id": "call_1",
                "output": [
                    {"type": "encrypted_content", "encrypted_content": "plain tool output"}
                ]
            }
        ]
    })).await;
    assert_attempts(&res, StatusCode::OK, "1");
    assert_eq!(read_json(res, 1024).await["id"], "resp-sanitized-ok");
    let captured = seen.lock().await.pop().unwrap();
    assert_eq!(captured["input"][0]["encrypted_content"], valid_fernet);
    assert_eq!(captured["input"][1]["content"][1]["type"], "input_text");
    assert_eq!(captured["input"][1]["content"][1]["text"], "Review finding (block before Phase 15 report/run): plain text");
    assert_eq!(captured["input"][2]["content"][0]["type"], "encrypted_content");
    assert_eq!(captured["input"][2]["content"][0]["encrypted_content"], valid_fernet);
    assert_eq!(captured["input"][3]["output"][0]["type"], "input_text");
    assert_eq!(captured["input"][3]["output"][0]["text"], "plain tool output");
});

gateway_test!(responses_sse_response_failed_is_recorded_in_request_logs, h => {
    const FAILED: &str = "event: response.failed\ndata: {\"type\":\"response.failed\",\"response\":{\"status\":\"failed\",\"error\":{\"message\":\"Encrypted function output content could not be decrypted or decoded.\"}}}\n\n";
    let (url, hits) = responses_server(|hit| match hit {
        0 => sse(format!(":\n\ndata: {{\"type\":\"keepalive\"}}\n\n{FAILED}")),
        1 => completed_stream(),
        _ => sse(format!(
            "event: response.created\ndata: {{\"type\":\"response.created\",\"response\":{{\"id\":\"resp_q\",\"status\":\"queued\",\"output\":[]}}}}\n\nevent: response.queued\ndata: {{\"type\":\"response.queued\",\"response\":{{\"id\":\"resp_q\",\"status\":\"queued\"}}}}\n\n{FAILED}"
        )),
    }).await;
    h.setting("retry_base_backoff_ms", "20").await;
    let (key, _) = h.queue("sse-err-log", &url).await;
    // keepalive before response.failed is retried before commit.
    let first = h.relay(&key, RESPONSES, RETRY_REQUEST).await;
    assert_attempts(&first, StatusCode::OK, "2");
    assert!(read_sse(first, 4096).await.contains("response.completed"));
    // Committed stream ending in response.failed forwards as 200 and logs the embedded error.
    let second = h.relay(&key, RESPONSES, RETRY_REQUEST).await;
    assert_attempts(&second, StatusCode::OK, "1");
    assert!(read_sse(second, 4096).await.contains("Encrypted function output content could not be decrypted or decoded."));
    assert_eq!(hits.load(Ordering::SeqCst), 3);
    wait_until(20, async || {
        let err: Option<Option<String>> = sqlx::query_scalar("SELECT error FROM request_logs ORDER BY id DESC LIMIT 1")
            .fetch_optional(&h.state.db)
            .await
            .unwrap();
        err.flatten().as_deref() == Some("response.failed: Encrypted function output content could not be decrypted or decoded.")
    }).await.unwrap();
});

gateway_test!(concurrency_quota_migration_recovers_only_false_exhaustion, h => {
    let pid = h.provider("pool", "https://example.org", &["first", "second", "third", "fourth"], RESPONSES_PROVIDER).await;
    h.update("UPDATE provider_keys SET status='exhausted', status_reason='当前线路类型的普通并发保留额度已用尽，请稍后重试 (request id: example)', next_recheck_at=100 WHERE provider_id=?", pid).await;
    h.update("UPDATE provider_keys SET status_reason='账户额度已用尽' WHERE provider_id=? AND priority=1", pid).await;
    h.update("UPDATE provider_keys SET status='invalid' WHERE provider_id=? AND priority=2", pid).await;
    h.update("UPDATE provider_keys SET status='disabled' WHERE provider_id=? AND priority=3", pid).await;
    sqlx::raw_sql(include_str!("../migrations/0010_concurrency_quota.sql")).execute(&h.state.db).await.unwrap();
    assert_eq!(h.statuses(pid).await, ["active", "exhausted", "invalid", "disabled"]);
    let cleared: bool = sqlx::query_scalar("SELECT status_reason IS NULL AND next_recheck_at IS NULL FROM provider_keys WHERE provider_id=? AND priority=0")
        .bind(pid).fetch_one(&h.state.db).await.unwrap();
    assert!(cleared);
    let rules: i64 = sqlx::query_scalar("SELECT count(*) FROM error_rules WHERE status_codes='429' AND action='RATE_LIMITED' AND priority < 10")
        .fetch_one(&h.state.db).await.unwrap();
    assert_eq!(rules, 1);
});

gateway_test!(test_pending_queue_retries_without_putting_the_key_on_cooldown, h => {
    let (url, hits) = responses_server(|hit| match hit {
        2 | 6 | 8 | 10 => completed_stream(), 7 => rate_limited(PENDING, Some("120")), 9 => rate_limited("Requests per minute exceeded", Some("120")),
        0 => rate_limited(PENDING, Some("1")), _ => rate_limited(PENDING, None),
    }).await;
    let (gateway_key, key) = h.queue("queue", &url).await;
    let send = || h.relay(&gateway_key, RESPONSES, QUEUE_REQUEST);
    let health = || h.state.runtime.key_runtime(&key).health();
    let started = std::time::Instant::now();
    let res = send().await; assert_attempts(&res, StatusCode::OK, "3");
    assert!(started.elapsed() >= Duration::from_secs(1));
    assert!(read_text(res, 1_024).await.contains("response.created"));
    let res = send().await; assert_attempts(&res, StatusCode::TOO_MANY_REQUESTS, "3");
    assert!(!res.headers().contains_key("retry-after"));
    assert_eq!(health().status, KeyStatus::Active);
    let resumed = send().await; assert_attempts(&resumed, StatusCode::OK, "1");
    drop(resumed);
    let res = send().await; assert_attempts(&res, StatusCode::TOO_MANY_REQUESTS, "1");
    assert_eq!(res.headers()["retry-after"], "120");
    assert_eq!(send().await.status(), StatusCode::OK);
    let res = expect_status(send().await, StatusCode::TOO_MANY_REQUESTS); assert_eq!(res.headers()["retry-after"], "120");
    let health = health(); assert_eq!(health.status, KeyStatus::Active);
    assert_eq!(health.cooldown_until, None);
    let next = send().await; assert_attempts(&next, StatusCode::OK, "1");
    assert_eq!(hits.load(Ordering::SeqCst), 11);
});

gateway_test!(test_keep_retrying_pending_requests_setting_and_deadline, h => {
    let admin = h.login().await;
    let get_settings = expect_status(admin.get("/api/admin/settings").await, StatusCode::OK);
    let initial_settings = read_json(get_settings, 8_192).await; assert_eq!(initial_settings["keep_retrying_pending_requests"], json!(false));
    expect_status(
        admin.send(Request::put("/api/admin/settings"), json!({"keep_retrying_pending_requests": true, "max_attempts": 2, "request_timeout_ms": 15_000})).await,
        StatusCode::OK);
    assert!(h.state.runtime.config.load().settings.keep_retrying_pending_requests);
    let (url, hits) = responses_server(|hit| match hit {
        4 | 100.. => completed_stream(), 5 => rate_limited(PENDING, Some("120")), _ => rate_limited(PENDING, None),
    }).await;
    let (gateway_key, key) = h.queue("queue-unlimited", &url).await;
    let send = || h.relay(&gateway_key, RESPONSES, QUEUE_REQUEST);
    let health = || h.state.runtime.key_runtime(&key).health();
    // Succeeds on attempt 5 (exceeding both max_attempts=2 and default 2 queue retries).
    let res = send().await; assert_attempts(&res, StatusCode::OK, "5");
    assert_eq!(health().status, KeyStatus::Active);
    assert!(read_text(res, 1_024).await.contains("response.created"));
    // Retry-After exceeding the remaining deadline returns immediately without cooling down the key.
    let started = std::time::Instant::now();
    let res = send().await; assert_attempts(&res, StatusCode::TOO_MANY_REQUESTS, "1");
    assert_eq!(res.headers()["retry-after"], "120");
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(health().status, KeyStatus::Active);
    // Lower deadline to 6s and verify retries keep going past 3 attempts until the deadline bounds them.
    expect_status(admin.send(Request::put("/api/admin/settings"), json!({ "request_timeout_ms": 6_000 })).await, StatusCode::OK);
    let res = expect_status(send().await, StatusCode::TOO_MANY_REQUESTS);
    let deadline_attempts: usize = res.headers()["x-gateway-attempts"].to_str().unwrap().parse().unwrap(); assert!(deadline_attempts >= 4);
    assert_eq!(health().status, KeyStatus::Active);
    // Key stayed active so the next request succeeds immediately once upstream admits it.
    hits.store(100, Ordering::SeqCst);
    let resumed = send().await; assert_attempts(&resumed, StatusCode::OK, "1");
});

gateway_test!(test_sse_peek_failover_fragmented_utf8_and_disconnect_cancellation, h => {
    // Provider 1 returns HTTP 200 SSE with embedded error event
    let p1_router = Router::new().route(MESSAGES,
        post(|| async {
            let body = "event: error\ndata: {\"error\":{\"message\":\"您的额度不足\"}}\n\n";
            sse(body)
        }));
    // Provider 2 streams valid fragmented UTF-8 SSE chunks with Anthropic usage
    let p2_router = Router::new().route(MESSAGES,
        post(|| async {
            let chunks: Vec<Result<Bytes, std::io::Error>> = vec![
                Ok(Bytes::from_static(b": keepalive\n\n")),
                Ok(Bytes::from_static(b"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":42}}}\n\n")),
                // Split multi-byte UTF-8 "你好" across chunks
                Ok(Bytes::copy_from_slice(&b"event: content_block_delta\ndata: {\"delta\":{\"text\":\""[..])),
                Ok(Bytes::copy_from_slice(&"你好".as_bytes()[..2])),
                Ok(Bytes::copy_from_slice(&"你好".as_bytes()[2..])),
                Ok(Bytes::from_static(b"\"}}\n\n")),
                Ok(Bytes::from_static(b"event: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":17}}\n\n")),
            ];
            sse(Body::from_stream(futures_util::stream::iter(chunks)))
        }));
    let url1 = spawn_mock_server(p1_router).await;
    let url2 = spawn_mock_server(p2_router).await;
    let p1 = h.provider("sse-err", &url1, &["sk-1"], ANTHROPIC_PROVIDER).await;
    let p2 = h.provider("sse-ok", &url2, &["sk-2"], ANTHROPIC_PROVIDER).await;
    h.attach_to_default_route(&[p1, p2]).await;
    let gk = h.add_gateway_key("claude-code", None).await;
    let res = expect_status(h.relay(&gk, MESSAGES, json!({"model": "claude-3-7-sonnet-20250219", "stream": true, "messages": []})).await, StatusCode::OK);
    assert_eq!(res.headers().get("x-gateway-provider").unwrap(), "sse-ok"); assert_eq!(res.headers().get("x-accel-buffering").unwrap(), "no");
    let text = read_text(res, 65536).await; assert!(text.contains("你好"));
    // Wait for batched log writer flush
    tokio::time::sleep(Duration::from_millis(250)).await;
    let (in_tok, out_tok, failovers): (Option<i64>, Option<i64>, i64) =
        sqlx::query_as("SELECT input_tokens, output_tokens, failovers FROM request_logs ORDER BY id DESC LIMIT 1").fetch_one(&h.state.db).await.unwrap();
    assert_eq!(in_tok, Some(42));
    assert_eq!(out_tok, Some(17));
    assert_eq!(failovers, 1);
    // Test client disconnect cancels slow upstream and releases concurrency permit
    let cancelled = Arc::new(AtomicUsize::new(0));
    let cancelled_clone = Arc::clone(&cancelled);
    let slow_router = Router::new().route(MESSAGES,
        post(move || {
            let flag = Arc::clone(&cancelled_clone);
            async move {
                struct DropGuard(Arc<AtomicUsize>);
                impl Drop for DropGuard { fn drop(&mut self) { self.0.fetch_add(1, Ordering::SeqCst); } }
                let s = async_stream::stream! {
                    let _guard = DropGuard(flag);
                    yield Ok::<Bytes, std::io::Error>(Bytes::from_static(b"data: {\"hello\":1}\n\n"));
                    tokio::time::sleep(Duration::from_secs(30)).await;
                    yield Ok(Bytes::from_static(b"data: {\"chunk\":1}\n\n"));
                };
                sse(Body::from_stream(s))
            }
        }));
    let url_slow = spawn_mock_server(slow_router).await;
    let p_slow = h.provider("slow", &url_slow, &["sk-slow"], ProviderSpec { max_concurrency: 1, ..ANTHROPIC_PROVIDER }).await;
    h.attach_to_default_route(&[p_slow]).await;
    let slow_gateway_key_id = h.key_id(&gk).await;
    let key = h.state.runtime.config.load().keys_by_provider[&p_slow][0].clone();
    let rt = h.state.runtime.key_runtime(&key);
    let disconnect = async || {
        let response = expect_status(h.relay(&gk, MESSAGES, json!({"model": "claude-3-7-sonnet-20250219", "stream": true})).await, StatusCode::OK);
        let mut stream = response.into_body().into_data_stream();
        assert!(stream.next().await.unwrap().is_ok());
    };
    // An uncapped key stays enabled after a mid-stream disconnect.
    disconnect().await;
    wait_until(25, async || cancelled.load(Ordering::SeqCst) >= 1 && rt.in_flight.load(Ordering::Acquire) == 0).await
        .expect("client disconnect should cancel upstream and release concurrency permit");
    let (enabled, _, reason) = h.spend(slow_gateway_key_id).await; assert_eq!((enabled, reason), (1, None));
    // Before final usage, a capped key must persist the unknown-cost lock.
    h.cap(slow_gateway_key_id, 1_000_000).await;
    disconnect().await;
    wait_until(25, async || {
        if cancelled.load(Ordering::SeqCst) < 2 { return false; }
        let (enabled, _, reason) = h.spend(slow_gateway_key_id).await;
        enabled == 0 && reason.as_deref() == Some("unknown_cost")
    }).await.expect("mid-stream disconnect on capped key should persist the unknown-cost lock");
    let (enabled, _, reason) = h.spend(slow_gateway_key_id).await; assert_eq!((enabled, reason.as_deref()), (0, Some("unknown_cost")));
    assert_eq!(rt.in_flight.load(Ordering::Acquire), 0);
});

gateway_test!(test_concurrent_requests_timeout_and_additional_endpoints, h => {
    let fast_router = Router::new().route("/v1/messages/count_tokens", post(|| async { Json(json!({"input_tokens": 123})) }))
        .route(RESPONSES, post(|| async { Json(json!({"id": "resp_1", "output": [], "usage": {"input_tokens": 10, "output_tokens": 20}})) })).route(
            CHAT,
            post(|| async {
                tokio::time::sleep(Duration::from_millis(30)).await;
                Json(json!({"choices": [{"message": {"content": "ok"}}], "usage": {"prompt_tokens": 1, "completion_tokens": 1}}))
            }));
    let stall_router = Router::new().route(CHAT,
        post(|| async {
            tokio::time::sleep(Duration::from_secs(5)).await;
            Json(json!({"choices": []}))
        }));
    let url_fast = spawn_mock_server(fast_router).await;
    let url_stall = spawn_mock_server(stall_router).await;
    // Stall provider with 1s timeout followed by fast provider with 2 keys and max_concurrency = 2
    let p_stall = h.provider("stall", &url_stall, &["sk-st"], ProviderSpec { timeout_ms: 1_000, ..CHAT_PROVIDER }).await;
    let p_fast = h.provider("fast", &url_fast, &["sk-f1", "sk-f2"],
            ProviderSpec { formats: &["openai-chat", "anthropic", "openai-responses"], strategy: "round_robin", max_concurrency: 4, ..CHAT_PROVIDER })
        .await;
    h.attach_to_default_route(&[p_stall, p_fast]).await;
    let gk = h.add_gateway_key("multi", None).await;
    // Timeout failover check
    let res = expect_status(h.relay(&gk, CHAT, json!({"model": "gpt-4o"})).await, StatusCode::OK);
    assert_eq!(res.headers().get("x-gateway-provider").unwrap(), "fast");
    let timed_out_key = h.gateway_key(&gk); assert!(timed_out_key.enabled);
    assert_eq!(timed_out_key.disabled_reason, None); assert_eq!(timed_out_key.spend_total_nano_usd, 2_000);
    // /v1/models, /v1/messages/count_tokens, and /v1/responses using the same gateway key
    h.attach_to_default_route(&[p_fast]).await;
    let models_res = expect_status(h.models(&gk).await, StatusCode::OK);
    let models_json = read_json(models_res, 65536).await; assert_eq!(models_json["object"], "list");
    assert!(models_json["data"].as_array().unwrap().len() >= 2);
    expect_status(h.relay(&gk, "/v1/messages/count_tokens", json!({"model": "claude-3-7-sonnet-20250219", "messages": []})).await, StatusCode::OK);
    expect_status(h.relay(&gk, RESPONSES, json!({"model": "gpt-4o", "input": "hi"})).await, StatusCode::OK);
    // 8 concurrent requests against round-robin pool
    let joins: Vec<_> = (0..8).map(|_| tokio::spawn(h.relay(&gk, CHAT, json!({"model": "gpt-4o"})))).collect();
    for join in joins { assert_eq!(join.await.unwrap().status(), StatusCode::OK); }
});

#[tokio::test]
async fn test_admin_auth_csrf_ssrf_and_persistence() {
    // allow_private_upstreams = false to verify SSRF protection!
    let h = TestHarness::new(false).await;
    // 1. Unauthenticated blocked
    expect_status(h.send(Request::get("/api/admin/providers"), Body::empty()).await, StatusCode::UNAUTHORIZED);
    // 2. Wrong password rejected
    expect_status(h.json(Request::post("/api/admin/login"), json!({"password": "wrong"})).await, StatusCode::UNAUTHORIZED);
    // 3. Valid login issues HttpOnly SameSite=Strict cookie + CSRF token
    let admin = h.login().await;
    // 4. Mutation without CSRF fails with 403
    expect_status(
        h.json(Request::post("/api/admin/providers").header(COOKIE, &admin.cookie), json!({"name": "x", "base_url": "https://api.openai.com"})).await,
        StatusCode::FORBIDDEN,
    );
    // 5. SSRF URL rejected with 400
    expect_status(
        admin.send(Request::post("/api/admin/providers"), json!({"name": "evil", "base_url": "http://169.254.169.254/latest/meta-data"})).await,
        StatusCode::BAD_REQUEST,
    );
    // 6. Valid provider creation + rule tester + audit logs
    let provider = json!({"name":"openai-prod", "base_url":"https://api.openai.com/v1", "keys":"sk-live-secret-1234567890"});
    expect_status(admin.send(Request::post("/api/admin/providers"), provider).await, StatusCode::CREATED);
    let provider_id: i64 = sqlx::query_scalar("SELECT id FROM providers WHERE name = 'openai-prod'").fetch_one(&h.state.db).await.unwrap();
    let payload = json!({"name": "mapped-key", "spend_limit_usd": "12.345678901",
        "model_map": {"gpt-6-luna": {"provider_id": provider_id, "model": "gpt-6.1-sol"}}});
    let gateway_key_response = expect_status(admin.send(Request::post("/api/admin/gateway-keys"), payload).await, StatusCode::CREATED);
    let gateway_key_body = read_json(gateway_key_response, 4096).await;
    let gateway_key_id = gateway_key_body["id"].as_i64().unwrap();
    let saved_spend_limit: Option<i64> =
        sqlx::query_scalar("SELECT spend_limit_nano_usd FROM gateway_keys WHERE id = ?").bind(gateway_key_id).fetch_one(&h.state.db).await.unwrap();
    assert_eq!(saved_spend_limit, Some(12_345_678_901));
    let update_key = |fields: Value| admin.send(Request::put(format!("/api/admin/gateway-keys/{gateway_key_id}")), fields);
    let key = || h.gateway_key(gateway_key_body["key"].as_str().unwrap());
    expect_status(update_key(json!({"name": "mapped-key"})).await, StatusCode::OK);
    let saved_map: String = sqlx::query_scalar("SELECT model_map FROM gateway_keys WHERE id = ?").bind(gateway_key_id).fetch_one(&h.state.db).await.unwrap();
    let saved_map: Value = serde_json::from_str(&saved_map).unwrap();
    assert_eq!(saved_map["gpt-6-luna"]["provider_id"], provider_id);
    assert_eq!(key().spend_limit_nano_usd, saved_spend_limit);
    for invalid in ["-1", "0.0000000001", "9223372036.854775808", "1.2.3"] {
        expect_status(update_key(json!({"name":"mapped-key", "spend_limit_usd":invalid})).await, StatusCode::BAD_REQUEST);
    }
    // Lowering a cap counts existing spend. Enabling alone cannot bypass it.
    h.update("UPDATE gateway_keys SET spend_total_nano_usd = 100 WHERE id = ?", gateway_key_id).await;
    for (fields, expected_reason) in [
        (json!({"spend_limit_usd":"0.000000050"}), Some("spend_limit")),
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
        let result = update_key(body).await;
        assert_eq!(result.status(), StatusCode::OK, "{fields}");
        assert_eq!(key().enabled, expected_reason.is_none(), "{fields}");
        assert_eq!(key().disabled_reason.as_deref(), expected_reason, "{fields}");
        assert_eq!(key().spend_total_nano_usd, 100);
    }
    h.update("UPDATE gateway_keys SET enabled = 0, disabled_reason = 'unknown_cost' WHERE id = ?", gateway_key_id).await;
    h.state.reload_config().await.unwrap();
    expect_status(update_key(json!({"name":"mapped-key", "spend_limit_usd":"20"})).await, StatusCode::OK);
    assert_eq!(key().disabled_reason.as_deref(), Some("unknown_cost"));
    expect_status(update_key(json!({"name":"mapped-key", "spend_limit_usd":null})).await, StatusCode::OK);
    assert!(key().enabled);
    assert_eq!(key().disabled_reason, None);
    h.update("UPDATE gateway_keys SET spend_limit_nano_usd = 20000000000, enabled = 0, disabled_reason = 'unknown_cost' WHERE id = ?", gateway_key_id).await;
    h.state.reload_config().await.unwrap();
    expect_status(update_key(json!({"name":"mapped-key", "enabled":true})).await, StatusCode::OK);
    assert!(key().enabled);
    assert_eq!(key().disabled_reason, None);
    let test_rule = admin.send(Request::post("/api/admin/rules/test"), json!({"status": 200, "body": "{\"error\":{\"message\":\"insufficient_quota\"}}"})).await;
    assert_eq!(test_rule.status(), StatusCode::OK);
    let tr_json = read_json(test_rule, 4096).await;
    assert_eq!(tr_json["action"], "EXHAUSTED");
    // 7. Backup, restore, key rotation, and restart persistence
    let backup_file = h._dir.path().join("backup.sqlite");
    backup_sqlite_to(&h.state.db, &backup_file).await.unwrap();
    assert!(backup_file.exists());
    let bundle = export_config_bundle(&h.state.db).await.unwrap();
    assert_eq!(bundle.providers.len(), 1);
    h.restore(&bundle, false).await;
    assert_eq!(key().id, gateway_key_id);
    assert_eq!(key().spend_limit_nano_usd, Some(20_000_000_000));
    assert_eq!(key().spend_total_nano_usd, 100);
    let rotated = rotate_encryption_key(&h.state.db, h.state.config.encryption_key.as_str(), "brand-new-rotated-encryption-key-32b!").await.unwrap();
    assert_eq!(rotated, 1);
    // Simulate restart by opening fresh pool against the same DB path
    let db_path = h.state.config.database_path.clone();
    let pool2 = init_pool(&db_path, 4).await.unwrap();
    let enc: String = sqlx::query_scalar("SELECT key_enc FROM provider_keys LIMIT 1").fetch_one(&pool2).await.unwrap();
    assert_eq!(decrypt_secret(&enc, "brand-new-rotated-encryption-key-32b!").unwrap().as_str(), "sk-live-secret-1234567890");
    assert!(decrypt_secret(&enc, h.state.config.encryption_key.as_str()).is_err());
    // 8. Health & readiness probes
    expect_status(h.send(Request::get("/healthz"), Body::empty()).await, StatusCode::OK);
    expect_status(h.send(Request::get("/readyz"), Body::empty()).await, StatusCode::OK);
}

gateway_test!(test_malformed_upstream_embedded_200_error_and_spa_assets, h => {
    // Provider 1 returns HTTP 200 with embedded JSON error
    let p1_router = Router::new().route(CHAT, post(|| async { Json(json!({"error": { "message": "credit balance is too low" }})) }));
    // Provider 2 returns empty HTTP 200 SSE stream (malformed)
    let p2_router = Router::new().route(CHAT, post(|| async { sse(Body::empty()) }));
    // Provider 3 returns healthy completion
    let p3_router = Router::new().route(CHAT,
        post(|| async {
            Json(json!({"choices": [{"message": {"role": "assistant", "content": "recovered"}}],
                "usage": {"prompt_tokens": 12, "completion_tokens": 8}}))
        }));
    let url1 = spawn_mock_server(p1_router).await;
    let url2 = spawn_mock_server(p2_router).await;
    let url3 = spawn_mock_server(p3_router).await;
    let p1 = h.provider("json-err-200", &url1, &["sk-1"], CHAT_PROVIDER).await;
    let p2 = h.provider("empty-sse", &url2, &["sk-2"], CHAT_PROVIDER).await;
    let p3 = h.provider("healthy", &url3, &["sk-3"], CHAT_PROVIDER).await;
    h.attach_to_default_route(&[p1, p2, p3]).await;
    let gk = h.add_gateway_key("k-malformed", None).await;
    let res = expect_status(h.relay(&gk, CHAT, json!({"model": "gpt-4o"})).await, StatusCode::OK);
    assert_eq!(res.headers().get("x-gateway-provider").unwrap(), "healthy"); assert_eq!(res.headers().get("x-gateway-attempts").unwrap(), "3");
    // Verify embedded React dashboard HTML is served at `/`
    let spa = expect_status(h.send(Request::get("/"), Body::empty()).await, StatusCode::OK);
    let html = read_text(spa, 65536).await; assert!(html.contains("<div id=\"root\">"));
    assert!(html.contains("/assets/"));
});

gateway_test!(test_cost_rollup_retention_and_legacy_d1_import, h => {
    let day_ms: i64 = 86_400_000;
    let old_ts = 20 * day_ms + 3_600_000; // completed historical UTC day
    sqlx::query(
        "INSERT INTO request_logs (ts, format, path, model, upstream_model, provider_id, gateway_key_id, status, latency_ms, cost_nano_usd, cache_tokens, cache_write_tokens, cache_read_savings_nano_usd)
         VALUES (?, 'anthropic', '/v1/messages', 'claude-sonnet-4', 'claude-sonnet-4', 1, 1, 200, 120, 5000000, 100, 50, 200000)").bind(old_ts)
    .execute(&h.state.db).await.unwrap();
    // Direct delete before rollup is blocked by SQLite trigger
    let blocked = sqlx::query("DELETE FROM request_logs").execute(&h.state.db).await; assert!(blocked.is_err());
    // Roll up completed days, then clean up old rolled logs
    let ref_time = 50 * day_ms;
    rollup_completed_days(&h.state.db, ref_time).await.unwrap();
    let deleted = cleanup_rolled_logs(&h.state.db, ref_time).await.unwrap(); assert_eq!(deleted, 1);
    let rolled_cost: i64 = sqlx::query_scalar("SELECT cost_nano_usd FROM daily_cost_rollup LIMIT 1").fetch_one(&h.state.db).await.unwrap();
    assert_eq!(rolled_cost, 5_000_000);
    // Create a mock legacy Cloudflare D1 SQLite database and import it with key re-encryption
    let legacy_path = h._dir.path().join("legacy-d1.sqlite");
    let legacy_pool = init_pool(&legacy_path, 2).await.unwrap();
    let legacy_secret = "old-cloudflare-d1-encryption-key-1234";
    let legacy_enc = encrypt_secret("sk-from-cloudflare-d1", legacy_secret).unwrap().strip_prefix("v1:").unwrap().to_string();
    let pid = sqlx::query(
        "INSERT INTO providers (name, base_url, formats, key_strategy) VALUES ('cf-relay', 'https://relay.example.com', '[\"anthropic\"]', 'round_robin')",
    ).execute(&legacy_pool).await.unwrap()
    .last_insert_rowid();
    execute!(&legacy_pool, "INSERT INTO provider_keys (provider_id, alias, key_enc, key_hint, priority) VALUES (?, 'cf-key-1', ?, 'sk-fro…d1', 0)";
        pid, &legacy_enc
    );
    legacy_pool.close().await;
    let (provs, keys, routes) =
        import_from_legacy_sqlite(&h.state.db, &legacy_path, Some(legacy_secret), h.state.config.encryption_key.as_str(), false).await.unwrap();
    assert_eq!(provs, 1);
    assert_eq!(keys, 1);
    assert!(routes >= 1);
    let imported_enc: String = sqlx::query_scalar("SELECT key_enc FROM provider_keys LIMIT 1").fetch_one(&h.state.db).await.unwrap();
    assert_eq!(decrypt_secret(&imported_enc, h.state.config.encryption_key.as_str()).unwrap().as_str(), "sk-from-cloudflare-d1");
});

gateway_test!(test_image_format_migration_and_default_provider_formats, h => {
    // Simulate pre-0002 providers: one OpenAI-chat relay and one Anthropic-only provider.
    let relay_id = h.provider("legacy-relay", "https://relay.example.com", &["sk-legacy"],
            ProviderSpec { formats: &["anthropic", "openai-chat", "openai-responses"], timeout_ms: 10_000, ..CHAT_PROVIDER }).await;
    let anthropic_id =
        h.provider("anthropic-only", "https://anthropic.example.com", &["sk-anth"], ProviderSpec { timeout_ms: 10_000, ..ANTHROPIC_PROVIDER }).await;
    sqlx::raw_sql(include_str!("../migrations/0002_enable_image_formats.sql")).execute(&h.state.db).await.unwrap();
    h.state.reload_config().await.unwrap();
    let cfg = h.state.runtime.config.load();
    for format in [WireFormat::OpenAiImageGeneration, WireFormat::OpenAiImageEdit] {
        assert!(cfg.providers[&relay_id].formats.contains(&format));
        assert!(!cfg.providers[&anthropic_id].formats.contains(&format));
    }
    // Also verify a newly created provider with omitted `formats` accepts /v1/images/generations
    let upstream = Router::new().route("/v1/images/generations", post(|| async { Json(json!({"created": 1, "data": [{"b64_json": "AAAA"}]})) }));
    let upstream_url = spawn_mock_server(upstream).await;
    let admin = h.login().await;
    expect_status(admin.send(Request::post("/api/admin/providers"),
                json!({"name": "default-formats-relay", "base_url": upstream_url, "keys": "sk-default-img", "add_to_default": true})).await,
        StatusCode::CREATED);
    let gateway_key = h.add_gateway_key("default-img-test", None).await;
    expect_status(h.relay(&gateway_key, "/v1/images/generations", json!({"model": "gpt-image-1", "prompt": "sunset"})).await, StatusCode::OK);
});

gateway_test!(test_responses_only_provider_key_test_fallback_and_no_cooldown, h => {
    let chat_hits = Arc::new(AtomicUsize::new(0));
    let responses_hits = Arc::new(AtomicUsize::new(0));
    let chat_hits_srv = chat_hits.clone();
    let responses_hits_srv = responses_hits.clone();
    let upstream_url = spawn_mock_server(Router::new().route(CHAT,
                post(move || {
                    let chat_hits = chat_hits_srv.clone();
                    async move {
                        chat_hits.fetch_add(1, Ordering::SeqCst);
                        (StatusCode::FORBIDDEN, Json(json!({"error": {"message": "API 接口 /v1/chat/completions 已关闭 (request id: 20261217063003)"}})))
                    }
                })).route(RESPONSES,
                post(move |Json(body): Json<Value>| {
                    let responses_hits = responses_hits_srv.clone();
                    async move {
                        responses_hits.fetch_add(1, Ordering::SeqCst);
                        let model = body["model"].as_str().unwrap_or("");
                        if model == "stream-only-model" && body["stream"].as_bool() != Some(true) {
                            return failed(StatusCode::BAD_REQUEST, "Stream must be set to true");
                        }
                        if body["stream"].as_bool() == Some(true) {
                            return ([(CONTENT_TYPE, "text/event-stream")],
                                "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\",\"error\":null}}\n\n")
                                .into_response();
                        }
                        (StatusCode::OK,
                            Json(json!({"id": "resp_123", "object": "response", "status": "completed", "error": null, "output": [{
                                    "type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "ok"}]}],
                                "usage": {"input_tokens": 2, "output_tokens": 1}}))).into_response()
                    }
                }))).await;
    let pid = h.provider("responses-only-relay", &upstream_url, &["sk-responses-only"],
            ProviderSpec { formats: &["anthropic", "openai-chat", "openai-responses"], ..CHAT_PROVIDER }).await;
    h.add_model_price("gpt-6.3-astra").await;
    h.update("UPDATE providers SET test_model = 'gpt-6.3-astra' WHERE id = ?", pid).await;
    h.attach_to_default_route(&[pid]).await;
    h.state.reload_config().await.unwrap();
    // Sign in as admin to exercise POST /api/admin/keys/:id/test
    let admin = h.login().await;
    let key = h.state.runtime.config.load().keys_by_provider[&pid][0].clone();
    // 1. Key test tries /v1/chat/completions (403 closed) and falls back to /v1/responses (200 JSON with "error": null).
    let test_key = async || {
        let res = expect_status(admin.send(Request::post(format!("/api/admin/keys/{}/test", key.id)), json!({})).await, StatusCode::OK);
        let body = read_json(res, 8192).await; assert_eq!(body["ok"], true);
        body
    };
    let test_json = test_key().await; assert!(test_json["message"].as_str().unwrap().contains(RESPONSES));
    assert_eq!(chat_hits.load(Ordering::SeqCst), 1);
    assert_eq!(responses_hits.load(Ordering::SeqCst), 1);
    let health = h.state.runtime.key_runtime(&key).health(); assert_eq!(health.status, KeyStatus::Active);
    assert_eq!(health.cooldown_until, None);
    // 2. Key test also succeeds when /v1/responses requires stream=true.
    h.update("UPDATE providers SET test_model = 'stream-only-model' WHERE id = ?", pid).await;
    h.state.reload_config().await.unwrap();
    test_key().await;
    // 3. A 403 on /v1/chat/completions does NOT put the key on cooldown; /v1/responses immediately works (non-streaming JSON with "error": null).
    let gk = h.add_gateway_key("responses-only-gk", None).await;
    expect_status(h.relay(&gk, CHAT, json!({"model": "gpt-6.3-astra", "messages": [{"role": "user", "content": "hi"}]})).await, StatusCode::TOO_MANY_REQUESTS);
    let health_after_403 = h.state.runtime.key_runtime(&key).health(); assert_eq!(health_after_403.status, KeyStatus::Active);
    assert_eq!(health_after_403.cooldown_until, None);
    let resp_res = h.responses(&gk, "hi").await; assert_attempts(&resp_res, StatusCode::OK, "1");
    let resp_body = read_json(resp_res, 8192).await; assert_eq!(resp_body["id"], "resp_123");
});

gateway_test!(test_transient_upstream_errors_keep_retrying_without_circuit_lockout, h => {
    h.setting("retry_base_backoff_ms", "20").await;
    h.setting("max_attempts", "8").await;
    h.state.reload_config().await.unwrap();
    let (url, hits) = responses_server(|hit| match hit {
        0 | 3 => failed(StatusCode::BAD_GATEWAY, "bad gateway"), 1 => failed(StatusCode::SERVICE_UNAVAILABLE, "temporarily unavailable"),
        2 => sse(Body::empty()), 4 => failed(StatusCode::GATEWAY_TIMEOUT, "upstream timeout"), 5 | 14 | 17 => completed_stream(),
        6..=13 => failed(StatusCode::BAD_GATEWAY, "upstream blip"), 15 | 16 => rate_limited("busy, try again", None),
        _ => failed(StatusCode::SERVICE_UNAVAILABLE, "forced failure"),
    }).await;
    let pid = h.provider("dobuos", &url, &["sk-dobuos"], RESPONSES_PROVIDER).await;
    h.attach_to_default_route(&[pid]).await;
    h.add_model_price("gpt-6.3-astra").await;
    let gateway_key = h.add_gateway_key("retry-test", None).await;
    h.cap(h.key_id(&gateway_key).await, 1_000_000).await;
    let send = || h.relay(&gateway_key, RESPONSES, RETRY_REQUEST);
    // 1. Retries past 5 consecutive failures and succeeds on attempt 6 without opening/half-opening.
    let res1 = send().await; assert_attempts(&res1, StatusCode::OK, "6");
    assert!(read_text(res1, 4096).await.contains("response.created"));
    let circuit = || h.state.runtime.provider_circuit(pid).snapshot(pid, chrono::Utc::now().timestamp_millis());
    let snap1 = circuit(); assert_eq!(snap1.state, CircuitState::Closed);
    assert_eq!(snap1.open_until_ms, None); assert_eq!(snap1.total_failures, 5);
    assert_eq!(snap1.total_successes, 1);
    // 2. Exhausting all 8 attempts returns 502, STILL keeps circuit closed (no cooldown / half-open),
    //    and the very next request succeeds on attempt 1.
    let res2 = send().await; assert_attempts(&res2, StatusCode::BAD_GATEWAY, "8");
    let snap2 = circuit(); assert_eq!(snap2.state, CircuitState::Closed);
    assert_eq!(snap2.open_until_ms, None);
    let res3 = send().await; assert_attempts(&res3, StatusCode::OK, "1");
    // 3. Short-lived 429 without Retry-After retries across rounds and succeeds on attempt 3.
    let res4 = send().await; assert_attempts(&res4, StatusCode::OK, "3");
    assert_eq!(hits.load(Ordering::SeqCst), 18);
    // 4. Multi-provider route tries provider 2 before retrying provider 1 in round 2.
    let (url_p1, p1_hits) = responses_server(|hit| {
        if hit == 0 { (StatusCode::BAD_GATEWAY, "p1 blip").into_response() } else {
            Json(json!({"id": "from-p1-round-2", "output": [], "usage": {"input_tokens": 1, "output_tokens": 1}})).into_response()
        }
    }).await;
    let (url_p2, p2_hits) = responses_server(|_| (StatusCode::SERVICE_UNAVAILABLE, "p2 blip").into_response()).await;
    let p1 = h.provider("multi-p1", &url_p1, &["sk-p1"], RESPONSES_PROVIDER).await;
    let p2 = h.provider("multi-p2", &url_p2, &["sk-p2"], RESPONSES_PROVIDER).await;
    h.attach_to_default_route(&[p1, p2]).await;
    let multi_res = expect_status(send().await, StatusCode::OK); assert_eq!(multi_res.headers()["x-gateway-provider"], "multi-p1");
    assert_eq!(multi_res.headers()["x-gateway-attempts"], "3");
    assert_eq!(p1_hits.load(Ordering::SeqCst), 2);
    assert_eq!(p2_hits.load(Ordering::SeqCst), 1);
    // 5. Explicit opt-in circuit breaker threshold > 0 still opens after threshold and closes when disabled.
    h.attach_to_default_route(&[pid]).await;
    h.update("UPDATE providers SET cb_failure_threshold = 1, cb_cooldown_s = 60 WHERE id = ?", pid).await;
    h.state.reload_config().await.unwrap();
    let cb_res = send().await; assert_attempts(&cb_res, StatusCode::BAD_GATEWAY, "1");
    assert_eq!(circuit().state, CircuitState::Open);
    // Migration 0006 resets cb_failure_threshold and retry_budget_percent to 0 and closes the circuit.
    h.setting("retry_budget_percent", "25").await;
    sqlx::raw_sql(include_str!("../migrations/0006_disable_provider_circuit_breaker_by_default.sql")).execute(&h.state.db).await.unwrap();
    h.state.reload_config().await.unwrap();
    let cfg = h.state.runtime.config.load(); assert_eq!(cfg.providers[&pid].cb_failure_threshold, 0);
    assert_eq!(cfg.settings.retry_budget_percent, 0);
    assert_eq!(circuit().state, CircuitState::Closed);
});

gateway_test!(test_provider_supports_streaming_option_proxy_admin_backup_and_failover, h => {
    h.setting("retry_base_backoff_ms", "20").await;
    h.state.reload_config().await.unwrap();
    // 1. Admin API: default supports_streaming=true, explicit supports_streaming=false, and PUT toggle.
    let admin = h.login().await;
    let (non_stream_url, requests) = recording_provider(|path, body| {
        if body["stream"] == true {
            return failed(if path == RESPONSES { StatusCode::BAD_GATEWAY } else { StatusCode::BAD_REQUEST }, "streaming unsupported");
        }
        if path == CHAT && body.get("stream_options").is_some() { return failed(StatusCode::BAD_REQUEST, "stream_options requires stream=true"); }
        match path {
            CHAT => Json(json!({"id": "chatcmpl-nonstream", "object": "chat.completion", "created": 1700000000,
                "model": "gemini-4-neon", "choices": [{"index": 0, "message": {"role": "assistant",
                        "content": "Hello from non-streaming chat!", "reasoning_content": "Brief reasoning",
                        "tool_calls": [{"id": "call_chat_1", "type": "function",
                            "function": {"name": "lookup", "arguments": "{\"q\":\"rust\"}"}}]},
                    "finish_reason": "tool_calls"}], "usage": {"prompt_tokens": 100, "completion_tokens": 40,
                    "total_tokens": 140}})).into_response(),
            RESPONSES => Json(json!({"id": "resp-nonstream", "object": "response", "created_at": 1700000000, "status": "completed",
                "model": "gpt-6.3-astra", "output": [{"id": "msg_nonstream", "type": "message", "status": "completed",
                        "role": "assistant",
                        "content": [{"type": "output_text", "text": "Hello from responses!", "annotations": []}]}, {
                        "id": "fc_nonstream", "type": "function_call", "status": "completed", "call_id": "call_resp_1",
                        "name": "read_file", "arguments": "{\"path\":\"Cargo.toml\"}"}], "usage": {"input_tokens": 200,
                    "output_tokens": 55, "total_tokens": 255}})).into_response(),
            MESSAGES => Json(json!({"id": "msg-nonstream", "type": "message", "role": "assistant", "model": "claude-sonnet-5-5",
                "content": [{"type": "thinking", "thinking": "Thinking...", "signature": "sig_1"},
                    {"type": "text", "text": "Hello from Anthropic!"},
                    {"type": "tool_use", "id": "toolu_1", "name": "bash", "input": {"cmd": "pwd"}}],
                "stop_reason": "tool_use", "stop_sequence": null, "usage": {"input_tokens": 80, "output_tokens": 30}})).into_response(),
            _ => StatusCode::NOT_FOUND.into_response(),
        }
    }).await;
    let create = async |payload: Value| {
        let response = expect_status(admin.send(Request::post("/api/admin/providers"), payload).await, StatusCode::CREATED);
        read_json(response, 4096).await["id"].as_i64().unwrap()
    };
    let default_pid = create(json!({"name": "default-stream-provider", "base_url": non_stream_url, "keys": "sk-default-stream",
        "add_to_default": false})).await;
    let non_stream_pid = create(json!({"name": "non-stream-provider", "base_url": non_stream_url, "supports_streaming": false,
        "keys": "sk-non-stream", "add_to_default": true})).await;
    // Verify GET /api/admin/providers exposes supports_streaming accurately
    let list_res = expect_status(admin.get("/api/admin/providers").await, StatusCode::OK);
    let list_body = read_json(list_res, 32_768).await;
    let providers = list_body["providers"].as_array().unwrap();
    for (id, expected) in [(default_pid, true), (non_stream_pid, false)] {
        let provider = providers.iter().find(|p| p["id"] == id).unwrap(); assert_eq!(provider["supports_streaming"], expected);
    }
    // Toggle supports_streaming via PUT /api/admin/providers/:id and back to false
    for enabled in [true, false] {
        expect_status(admin.send(Request::put(format!("/api/admin/providers/{non_stream_pid}")), json!({"supports_streaming": enabled})).await, StatusCode::OK);
        assert_eq!(h.state.runtime.config.load().providers[&non_stream_pid].supports_streaming, enabled);
    }
    // 2. Backup/restore preserves supports_streaming=false and defaults missing field to true.
    let bundle = export_config_bundle(&h.state.db).await.unwrap();
    let supports_streaming = |bundle: &ConfigBackupBundle, name: &str| bundle.providers.iter().find(|p| p.name == name).unwrap().supports_streaming;
    assert!(!supports_streaming(&bundle, "non-stream-provider"));
    let mut bundle_val = serde_json::to_value(&bundle).unwrap();
    // Simulate a pre-migration backup missing `supports_streaming` on the default provider
    for p in bundle_val["providers"].as_array_mut().unwrap() {
        if p["name"] == "default-stream-provider" { p.as_object_mut().unwrap().remove("supports_streaming"); }
    }
    let decoded_bundle: ConfigBackupBundle = serde_json::from_value(bundle_val).unwrap();
    assert!(supports_streaming(&decoded_bundle, "default-stream-provider"));
    h.restore(&decoded_bundle, true).await;
    let reloaded = h.state.runtime.config.load();
    let restored = |name: &str| reloaded.providers.values().find(|p| p.name == name).unwrap();
    let restored_non_stream_pid = restored("non-stream-provider").id; assert!(!reloaded.providers[&restored_non_stream_pid].supports_streaming);
    assert!(restored("default-stream-provider").supports_streaming);
    h.add_model_price("gemini-4-neon").await;
    h.add_model_price("gpt-6.3-astra").await;
    h.add_model_price("claude-sonnet-5-5").await;
    h.attach_to_default_route(&[restored_non_stream_pid]).await;
    let gk = h.add_gateway_key("non-stream-client", None).await;
    // 3. OpenAI Chat streaming client -> non-streaming provider
    let chat_res = h.json(Request::post(CHAT).header(AUTHORIZATION, format!("Bearer {gk}")).header(ACCEPT, "text/event-stream"),
            json!({"model": "gemini-4-neon", "stream": true, "stream_options": {"include_usage": true},
                "extra_passthrough": "keep-me", "messages": [{"role": "user", "content": "hi"}]})).await;
    let chat_sse = read_sse(chat_res, 16_384).await;
    contains_all(&chat_sse, &["Hello from non-streaming chat!", "\"reasoning_content\":\"Brief reasoning\"", "\"index\":0",
        "\"finish_reason\":\"tool_calls\"", "\"completion_tokens\":40"]);
    assert!(chat_sse.ends_with("data: [DONE]\n\n"));
    let chat_reqs = requests.lock().await; assert_eq!(chat_reqs.len(), 1);
    assert_eq!(chat_reqs[0].0["stream"], false); assert!(chat_reqs[0].0.get("stream_options").is_none());
    assert_eq!(chat_reqs[0].0["extra_passthrough"], "keep-me"); assert_eq!(chat_reqs[0].1.as_deref(), Some("application/json"));
    drop(chat_reqs);
    // 4. OpenAI Responses streaming client -> non-streaming provider
    let resp_res = h.relay(&gk, RESPONSES, json!({"model": "gpt-6.3-astra", "stream": true, "input": "hello"})).await;
    let resp_sse = read_sse(resp_res, 32_768).await;
    contains_all(&resp_sse, &["event: response.created\n", "event: response.output_text.delta\n", "Hello from responses!",
        "event: response.function_call_arguments.delta\n", "event: response.output_item.done\n", "event: response.completed\n"]);
    assert_eq!(requests.lock().await[1].0["stream"], false);
    // 5. Anthropic Messages streaming client -> non-streaming provider
    let anth_res = h.relay(&gk, MESSAGES,
            json!({"model": "claude-sonnet-5-5", "max_tokens": 128, "stream": true, "messages": [{"role": "user", "content": "hello"}]
            })).await;
    let anth_sse = read_sse(anth_res, 32_768).await;
    contains_all(&anth_sse, &["event: message_start\n", "thinking_delta", "signature_delta", "Hello from Anthropic!", "input_json_delta",
        "event: message_delta\n", "event: message_stop\n"]);
    assert_eq!(requests.lock().await[2].0["stream"], false);
    // 6. Non-streaming client request to non-streaming provider stays JSON (not converted to SSE).
    let plain_res = expect_status(
        h.relay(&gk, CHAT, json!({"model": "gemini-4-neon", "stream": false, "messages": [{"role": "user", "content": "plain"}]})).await,
        StatusCode::OK);
    assert!(plain_res.headers()[CONTENT_TYPE].to_str().unwrap().contains("application/json"));
    let plain_json = read_json(plain_res, 16_384).await; assert_eq!(plain_json["id"], "chatcmpl-nonstream");
    // Wait (poll without fixed sleep flakiness) for all 4 request logs to flush and verify tokens + stream flag.
    let mut logged: Vec<(String, i64, Option<i64>, Option<i64>)> = Vec::new();
    for _ in 0..80 {
        logged = sqlx::query_as("SELECT path, stream, input_tokens, output_tokens FROM request_logs ORDER BY id ASC").fetch_all(&h.state.db).await.unwrap();
        if logged.len() >= 4 { break; }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(logged.len(), 4);
    assert_eq!(logged[0], (CHAT.into(), 1, Some(100), Some(40)));
    assert_eq!(logged[1], (RESPONSES.into(), 1, Some(200), Some(55)));
    assert_eq!(logged[2], (MESSAGES.into(), 1, Some(80), Some(30)));
    assert_eq!(logged[3], (CHAT.into(), 0, Some(100), Some(40)));
    // 7. Failover from non-streaming primary (503) to streaming fallback preserves stream=true on fallback.
    let (failing_non_stream_url, primary) = recording_provider(|_, _| failed(StatusCode::SERVICE_UNAVAILABLE, "temporarily busy")).await;
    let (streaming_fallback_url, fallback) = recording_provider(|_, _|
        sse("event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_native_sse\"}}\n\n")).await;
    let fail_p1 = h.provider("fail-non-stream", &failing_non_stream_url, &["sk-fail-p1"], RESPONSES_PROVIDER).await;
    h.update("UPDATE providers SET supports_streaming = 0 WHERE id = ?", fail_p1).await;
    let ok_p2 = h.provider("ok-stream-fallback", &streaming_fallback_url, &["sk-ok-p2"], RESPONSES_PROVIDER).await;
    h.attach_to_default_route(&[fail_p1, ok_p2]).await;
    let fo_res = expect_status(h.relay(&gk, RESPONSES, RETRY_REQUEST).await, StatusCode::OK);
    assert_eq!(fo_res.headers()["x-gateway-provider"], "ok-stream-fallback");
    assert!(read_text(fo_res, 4096).await.contains("resp_native_sse"));
    for (captured, expected) in [(primary, false), (fallback, true)] {
        let calls = captured.lock().await;
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0["stream"], expected);
    }
    // 8. A test probe on a non-streaming provider must never retry with stream=true.
    let (probe_url, probes) = recording_provider(|_, _| failed(StatusCode::BAD_REQUEST, "stream parameter rejected")).await;
    let probe_pid = h.provider("no-stream-probe", &probe_url, &["sk-probe"], RESPONSES_PROVIDER).await;
    h.update("UPDATE providers SET supports_streaming = 0 WHERE id = ?", probe_pid).await;
    h.state.reload_config().await.unwrap();
    let cfg = h.state.runtime.config.load_full();
    let provider = &cfg.providers[&probe_pid];
    let key = &cfg.keys_by_provider[&probe_pid][0];
    let probe_result = h.state.upstream.test_key(provider, key, &cfg.rules, h.state.config.encryption_key.as_str()).await; assert!(!probe_result.ok);
    let probes = probes.lock().await;
    assert_eq!(probes.len(), 1);
    assert_ne!(probes[0].0["stream"], true);
});

gateway_test!(test_per_request_balance_shortfall_keeps_key_active_and_fails_over, h => {
    h.setting("retry_base_backoff_ms", "20").await;
    h.state.reload_config().await.unwrap();
    let low_hits = Arc::new(AtomicUsize::new(0));
    let high_hits = Arc::new(AtomicUsize::new(0));
    let low_hits_srv = Arc::clone(&low_hits);
    let high_hits_srv = Arc::clone(&high_hits);
    let upstream_url = spawn_mock_server(Router::new().route(RESPONSES,
        post(move |headers: HeaderMap, Json(body): Json<Value>| {
            let low_hits = Arc::clone(&low_hits_srv);
            let high_hits = Arc::clone(&high_hits_srv);
            async move {
                let auth = authorization(&headers);
                let input = body.get("input").and_then(Value::as_str).unwrap_or("");
                if auth.contains("sk-low-balance") {
                    low_hits.fetch_add(1, Ordering::SeqCst);
                    if input == "large" || body["max_output_tokens"] == 16 {
                        failed(StatusCode::PAYMENT_REQUIRED, "Insufficient balance (estimated ¥4.47, current ¥4.02); no fee was charged.")
                    } else if input == "empty" {
                        failed(StatusCode::PAYMENT_REQUIRED, "Insufficient balance (current ¥0.00); no fee was charged.")
                    } else { completed("resp_from_low", 10) }
                } else {
                    high_hits.fetch_add(1, Ordering::SeqCst);
                    completed("resp_from_high", 70)
                }
            }
        }),
    )).await;
    // 1. Multi-key provider: large request fails over from sk-low-balance to sk-high-balance
    //    without marking sk-low-balance exhausted; subsequent small request still uses sk-low-balance.
    let pid_multi = h.provider("infini-multi", &upstream_url, &["sk-low-balance", "sk-high-balance"], RESPONSES_PROVIDER).await;
    let route_multi = h.add_route("infini-multi-route", &[], 10, &[pid_multi]).await;
    h.add_model_price("gpt-6.3-astra").await;
    let gk_multi = h.add_gateway_key("gk-multi", Some(route_multi)).await;
    let res_large = h.responses(&gk_multi, "large").await; assert_attempts(&res_large, StatusCode::OK, "2");
    assert!(read_text(res_large, 4096).await.contains("resp_from_high"));
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(h.statuses(pid_multi).await, ["active", "active"]);
    let res_small = h.responses(&gk_multi, "small").await; assert_attempts(&res_small, StatusCode::OK, "1");
    assert!(read_text(res_small, 4096).await.contains("resp_from_low"));
    assert_eq!(low_hits.load(Ordering::SeqCst), 2);
    assert_eq!(high_hits.load(Ordering::SeqCst), 1);
    // 2. Single-key provider with no concurrent requests: returns 402 after 1 attempt (no retry loop),
    //    keeps key active so smaller requests still succeed, and still exhausts on `current ¥0.00`.
    let pid_single = h.provider("infini-single", &upstream_url, &["sk-low-balance"], RESPONSES_PROVIDER).await;
    let route_single = h.add_route("infini-single-route", &[], 11, &[pid_single]).await;
    let gk_single = h.add_gateway_key("gk-single", Some(route_single)).await;
    let res_402 = h.responses(&gk_single, "large").await; assert_attempts(&res_402, StatusCode::PAYMENT_REQUIRED, "1");
    assert!(read_text(res_402, 4096).await.contains("estimated ¥4.47, current ¥4.02"));
    expect_status(h.responses(&gk_single, "small").await, StatusCode::OK);
    // A diagnostic probe can hit the same pre-hold as a user request.
    let key_id = h.state.runtime.config.load().keys_by_provider[&pid_single][0].id;
    let probe = h.login().await.send(Request::post(format!("/api/admin/keys/{key_id}/test")), json!({})).await;
    assert_eq!(read_json(probe, 4096).await["status"], 402);
    assert_eq!(h.statuses(pid_single).await, ["active"]);
    // Genuinely zero-balance response still marks the key exhausted.
    expect_status(h.responses(&gk_single, "empty").await, StatusCode::PAYMENT_REQUIRED);
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(h.statuses(pid_single).await, ["exhausted"]);
});

gateway_test!(test_per_request_balance_shortfall_retries_while_concurrent_request_in_flight, h => {
    h.setting("retry_base_backoff_ms", "20").await;
    h.state.reload_config().await.unwrap();
    let slow_started = Arc::new(Notify::new());
    let release_slow = Arc::new(Notify::new());
    let prehold_active = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let second_hits = Arc::new(AtomicUsize::new(0));
    let slow_started_srv = Arc::clone(&slow_started);
    let release_slow_srv = Arc::clone(&release_slow);
    let prehold_srv = Arc::clone(&prehold_active);
    let second_hits_srv = Arc::clone(&second_hits);
    let upstream_url = spawn_mock_server(Router::new().route(RESPONSES,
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
                    completed("resp_slow", 20)
                } else {
                    let hit = second_hits.fetch_add(1, Ordering::SeqCst) + 1;
                    if hit == 1 && prehold.load(Ordering::SeqCst) {
                        // Release the concurrent request right after rejecting this first attempt so the next retry sees the restored balance.
                        let release = Arc::clone(&release_slow);
                        tokio::spawn(async move {
                            tokio::time::sleep(Duration::from_millis(25)).await;
                            release.notify_one();
                        });
                    }
                    if prehold.load(Ordering::SeqCst) {
                        failed(StatusCode::PAYMENT_REQUIRED, "Insufficient balance (estimated ¥2.83, current ¥2.66); no fee was charged.")
                    } else {
                        completed("resp_retried_ok", 45)
                    }
                }
            }
        }),
    )).await;
    let pid = h.provider("infini-concurrent", &upstream_url, &["sk-shared"], RESPONSES_PROVIDER).await;
    h.attach_to_default_route(&[pid]).await;
    let gk = h.add_gateway_key("gk-conc", None).await;
    let slow_task = tokio::spawn(h.relay(&gk, RESPONSES, json!({"model": "gpt-6.2-sol", "input": "slow-hold"})));
    slow_started.notified().await;
    let res2 = h.responses(&gk, "concurrent-second").await;
    let res1 = slow_task.await.unwrap(); assert_eq!(res1.status(), StatusCode::OK);
    assert_eq!(res2.status(), StatusCode::OK);
    let attempts2: usize = res2.headers()["x-gateway-attempts"].to_str().unwrap().parse().unwrap();
    assert!(attempts2 >= 2, "expected retry after concurrent pre-hold settled, got {attempts2}");
    assert!(second_hits.load(Ordering::SeqCst) >= 2);
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(h.statuses(pid).await, ["active"]);
});

gateway_test!(buffered_response_is_forwarded_and_charged_once, h => {
    let expected = Bytes::from(format!(r#"  {{"choices":[{{"message":{{"content":"{}"}}}}],"response":"opaque","error":null,"extra":{{"error":"nested"}},"usage":{{"prompt_tokens":11,"completion_tokens":7}}}}"#, "🦀".repeat(262144)));
    let reply = expected.clone();
    let hits = Arc::new(AtomicUsize::new(0));
    let calls = hits.clone();
    let url = spawn_mock_server(Router::new().route(CHAT, post(move || {
        let body = reply.clone();
        let first = calls.fetch_add(1, Ordering::SeqCst) == 0;
        async move { if first { Bytes::from_static(br#"{"choices":[],"response":"opaque","error":{"message":"server busy"}}"#) } else { body } }
    }))).await;
    h.setting("retry_base_backoff_ms", "20").await;
    let pid = h.provider("buffered", &url, &["fixture"], CHAT_PROVIDER).await;
    h.attach_to_default_route(&[pid]).await;
    let key = h.add_gateway_key("buffered", None).await;
    let id = h.key_id(&key).await;
    h.cap(id, 100_000).await;
    let res = h.relay(&key, CHAT, json!({"model":"gpt-4o"})).await;
    assert_attempts(&res, StatusCode::OK, "2");
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    assert!(to_bytes(res.into_body(), expected.len()).await.unwrap() == expected);
    assert_eq!(h.spend(id).await, (1, 18_000, None));
    let logs: Vec<(i64,i64,i64,i64)> = sqlx::query_as("SELECT input_tokens,output_tokens,failovers,cost_nano_usd FROM request_logs").fetch_all(&h.state.db).await.unwrap();
    assert_eq!(logs, [(11, 7, 1, 18_000)]);
});

gateway_test!(responses_failures_retry_only_before_stream_commit, h => {
    const FAILED: &str = "event: response.failed\ndata: {\"type\":\"response.failed\",\"response\":{\"error\":{\"message\":\"busy\"}}}\n\n";
    const START: &str = "data: {\"type\":\"response.created\",\"response\":{\"error\":null}}\n\n";
    let (url, hits) = responses_server(|hit| match hit {
        0 => sse(": keepalive\n\n"),
        1 => sse(format!("data: {{\"type\":\"ping\"}}\n\n{FAILED}")),
        2 => sse(FAILED.split_once('\n').unwrap().1),
        3 => completed_stream(), _ => sse(format!("{START}{FAILED}")),
    }).await;
    h.setting("retry_base_backoff_ms", "20").await;
    let (key, _) = h.queue("sse-commit", &url).await;
    let first = h.relay(&key, RESPONSES, RETRY_REQUEST).await;
    assert_attempts(&first, StatusCode::OK, "4");
    assert!(read_sse(first, 4096).await.contains("response.completed"));
    let second = h.relay(&key, RESPONSES, RETRY_REQUEST).await;
    assert_attempts(&second, StatusCode::OK, "1");
    assert_eq!(read_sse(second,4096).await, format!("{START}{FAILED}"));
    assert_eq!(hits.load(Ordering::SeqCst), 5);
});

gateway_test!(responses_preserve_output_limits_and_incomplete_events, h => {
    const INCOMPLETE: &str = "event: response.incomplete\ndata: {\"type\":\"response.incomplete\",\"response\":{\"status\":\"incomplete\",\"incomplete_details\":{\"reason\":\"max_output_tokens\"},\"usage\":{\"input_tokens\":1,\"output_tokens\":4096}}}\n\n";
    let (url, requests) = recording_provider(|_, _| sse(INCOMPLETE)).await;
    let (key, _) = h.queue("limits", &url).await;
    let mut body: Value = serde_json::from_str(RETRY_REQUEST).unwrap();
    for limit in [None, Some(8192)] {
        if let Some(n) = limit { body["max_output_tokens"] = json!(n); }
        let response = h.relay(&key, RESPONSES, &body).await;
        assert_attempts(&response, StatusCode::OK, "1");
        assert_eq!(read_sse(response, 1024).await, INCOMPLETE);
        assert_eq!(requests.lock().await.pop().unwrap().0, body);
    }
});

gateway_test!(busy_keys_release_on_disconnect_and_never_report_billing_errors, h => {
    let (url, hits) = responses_server(|_| sse(Body::from_stream(async_stream::stream! {
        yield Ok::<_,std::io::Error>(Bytes::from_static(b"data: {\"type\":\"response.created\"}\n\n"));
        std::future::pending::<()>().await;
    }))).await;
    let pid = h.provider("pool", &url, &["a","b"], ProviderSpec { max_concurrency: 1, ..RESPONSES_PROVIDER }).await;
    h.attach_to_default_route(&[pid]).await;
    let key = h.add_gateway_key("single", None).await;
    h.update("UPDATE gateway_keys SET max_concurrency=1 WHERE id=?", h.key_id(&key).await).await;
    let other = h.add_gateway_key("other", None).await;
    let send = |key: &str| h.relay(key, RESPONSES, RETRY_REQUEST);
    let a = expect_status(send(&key).await, StatusCode::OK);
    expect_status(send(&key).await, StatusCode::TOO_MANY_REQUESTS);
    let b = expect_status(send(&other).await, StatusCode::OK);
    assert_attempts(&send(&other).await, StatusCode::TOO_MANY_REQUESTS, "0");
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    // A follow-up can arrive just before the previous stream releases its slot.
    let (follow_up, ()) = tokio::join!(biased; send(&other), async { drop(a) });
    assert_attempts(&follow_up, StatusCode::OK, "1");
    drop(follow_up);
    let runtimes: Vec<_> = h.state.runtime.config.load().keys_by_provider[&pid].iter().map(|k| h.state.runtime.key_runtime(k)).collect();
    wait_until(10, async || runtimes[0].in_flight.load(Ordering::Acquire) == 0).await.unwrap();
    drop(expect_status(send(&key).await, StatusCode::OK));
    drop(b);
    wait_until(10, async || runtimes.iter().all(|k| k.in_flight.load(Ordering::Acquire) == 0)).await.unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), 4);
});

gateway_test!(preferred_origin_retries_after_fallback_400_and_image_limit_fails_over, h => {
    const BUSY: &str = "当前线路类型的普通并发保留额度已用尽，请稍后重试 (request id: example)";
    const IMG_LIMIT: &str = r#"model "gpt-6.3-astra" rejects images larger than 1048576 bytes (got 4091413 bytes)"#;
    let valid_fernet = format!("gAAAAABr{}", "M".repeat(120));
    let fernet_for_zx = valid_fernet.clone();

    let omniai_hits = Arc::new(AtomicUsize::new(0));
    let omniai_hits_srv = omniai_hits.clone();
    let slot_hit = Arc::new(tokio::sync::Notify::new());
    let slot_hit_srv = slot_hit.clone();
    let slot_freed = Arc::new(tokio::sync::Notify::new());
    let slot_freed_srv = slot_freed.clone();
    let omniai_url = spawn_mock_server(Router::new().route(RESPONSES, post(move |Json(body): Json<Value>| {
        let hits = omniai_hits_srv.clone();
        let slot_hit = slot_hit_srv.clone();
        let slot_freed = slot_freed_srv.clone();
        async move {
            hits.fetch_add(1, Ordering::SeqCst);
            let s = body.to_string();
            if s.contains("init-503") {
                return failed(StatusCode::SERVICE_UNAVAILABLE, "Service temporarily unavailable");
            }
            if s.contains("slot-freed-large-image") {
                slot_hit.notify_one();
                slot_freed.notified().await;
                return failed(StatusCode::BAD_REQUEST, IMG_LIMIT);
            }
            if s.contains("large-image") {
                return failed(StatusCode::BAD_REQUEST, IMG_LIMIT);
            }
            if s.contains("fallback-arbitrary-400") {
                return failed(StatusCode::BAD_REQUEST, "fallback provider rejected request");
            }
            completed("resp-from-omniai", 1)
        }
    }))).await;

    let zx_hits = Arc::new(AtomicUsize::new(0));
    let zx_hits_srv = zx_hits.clone();
    let zx_cont_hits = Arc::new(AtomicUsize::new(0));
    let zx_cont_srv = zx_cont_hits.clone();
    let zx_arb_hits = Arc::new(AtomicUsize::new(0));
    let zx_arb_srv = zx_arb_hits.clone();
    let zx_url = spawn_mock_server(Router::new().route(RESPONSES, post(move |Json(body): Json<Value>| {
        let hits = zx_hits_srv.clone();
        let cont_hits = zx_cont_srv.clone();
        let arb_hits = zx_arb_srv.clone();
        let fernet = fernet_for_zx.clone();
        async move {
            hits.fetch_add(1, Ordering::SeqCst);
            let s = body.to_string();
            if s.contains("init-503") {
                return sse(Body::from(format!(concat!(
                    "event: response.created\ndata: {{\"type\":\"response.created\",\"response\":{{\"id\":\"resp-zx-init\"}}}}\n\n",
                    "event: response.output_item.done\ndata: {{\"type\":\"response.output_item.done\",\"item\":{{\"id\":\"rs_zx\",\"type\":\"reasoning\",\"encrypted_content\":\"{}\"}}}}\n\n",
                    "event: response.completed\ndata: {{\"type\":\"response.completed\",\"response\":{{\"id\":\"resp-zx-init\",\"usage\":{{\"input_tokens\":10,\"output_tokens\":5}}}}}}\n\n"
                ), fernet)));
            }
            if s.contains("always-429") {
                return rate_limited(BUSY, Some("1"));
            }
            if s.contains("cont-large-image") {
                return if cont_hits.fetch_add(1, Ordering::SeqCst) == 0 {
                    rate_limited(BUSY, None)
                } else {
                    completed("resp-zx-recovered", 1)
                };
            }
            if s.contains("fallback-arbitrary-400") {
                return if arb_hits.fetch_add(1, Ordering::SeqCst) == 0 {
                    rate_limited(BUSY, None)
                } else {
                    completed("resp-zx-after-arbitrary-400", 1)
                };
            }
            completed("resp-zx-ok", 1)
        }
    }))).await;

    h.setting("retry_base_backoff_ms", "20").await;
    h.setting("max_attempts", "4").await;
    let p_omniai = h.provider("omniai", &omniai_url, &["omni-k1", "omni-k2"], RESPONSES_PROVIDER).await;
    let p_zx = h.provider("12zx-2", &zx_url, &["zx-k1"], ProviderSpec { max_concurrency: 1, ..RESPONSES_PROVIDER }).await;
    h.attach_to_default_route(&[p_omniai, p_zx]).await;
    let key = h.add_gateway_key("route-omni", None).await;

    // 1. Seed Preferred affinity on 12zx-2 (omniai returns 503, failover succeeds on 12zx-2).
    let init = h.relay(&key, RESPONSES, json!({"model": "gpt-6.3-astra", "input": "init-503", "stream": true})).await;
    assert_attempts(&init, StatusCode::OK, "2");
    assert_eq!(init.headers()["x-gateway-provider"], "12zx-2");
    assert!(read_sse(init, 4096).await.contains("resp-zx-init"));

    // 2. Exact incident replay: 12zx-2 hits transient 429 -> failover omniai rejects 4MB image with 400
    //    -> relay skips omniai (never tries omni-k2 or round 1) and retries 12zx-2 -> 200 OK.
    omniai_hits.store(0, Ordering::SeqCst);
    zx_hits.store(0, Ordering::SeqCst);
    let cont = h.relay(&key, RESPONSES, json!({
        "model": "gpt-6.3-astra",
        "store": false,
        "input": [
            {"type": "reasoning", "id": "rs_zx", "encrypted_content": valid_fernet},
            {"type": "message", "role": "user", "content": "cont-large-image"}
        ]
    })).await;
    assert_attempts(&cont, StatusCode::OK, "3");
    assert_eq!(cont.headers()["x-gateway-provider"], "12zx-2");
    assert_eq!(read_json(cont, 1024).await["id"], "resp-zx-recovered");
    assert_eq!(omniai_hits.load(Ordering::SeqCst), 1);
    assert_eq!(zx_hits.load(Ordering::SeqCst), 2);

    // 3. Even an arbitrary non-image 400 on a non-origin fallback provider retries the preferred origin.
    omniai_hits.store(0, Ordering::SeqCst);
    zx_hits.store(0, Ordering::SeqCst);
    let arb = h.relay(&key, RESPONSES, json!({
        "model": "gpt-6.3-astra",
        "store": false,
        "input": [
            {"type": "reasoning", "id": "rs_zx", "encrypted_content": valid_fernet},
            {"type": "message", "role": "user", "content": "fallback-arbitrary-400"}
        ]
    })).await;
    assert_attempts(&arb, StatusCode::OK, "3");
    assert_eq!(arb.headers()["x-gateway-provider"], "12zx-2");
    assert_eq!(read_json(arb, 1024).await["id"], "resp-zx-after-arbitrary-400");
    assert_eq!(omniai_hits.load(Ordering::SeqCst), 1);
    assert_eq!(zx_hits.load(Ordering::SeqCst), 2);

    // 4. Turn 1 without affinity (omniai is position 0): image size 400 fails over once to 12zx-2 without retrying omniai keys.
    omniai_hits.store(0, Ordering::SeqCst);
    zx_hits.store(0, Ordering::SeqCst);
    let first_turn = h.relay(&key, RESPONSES, json!({"model": "gpt-6.3-astra", "input": "turn1-large-image"})).await;
    assert_attempts(&first_turn, StatusCode::OK, "2");
    assert_eq!(first_turn.headers()["x-gateway-provider"], "12zx-2");
    assert_eq!(read_json(first_turn, 1024).await["id"], "resp-zx-ok");
    assert_eq!(omniai_hits.load(Ordering::SeqCst), 1);
    assert_eq!(zx_hits.load(Ordering::SeqCst), 1);

    // 5. If preferred origin stays 429 across all retries after omniai rejected the image, return 429 (not 502) with Retry-After.
    omniai_hits.store(0, Ordering::SeqCst);
    zx_hits.store(0, Ordering::SeqCst);
    let still_busy = h.relay(&key, RESPONSES, json!({
        "model": "gpt-6.3-astra",
        "store": false,
        "input": [
            {"type": "reasoning", "id": "rs_zx", "encrypted_content": valid_fernet},
            {"type": "message", "role": "user", "content": "always-429-large-image"}
        ]
    })).await;
    assert_attempts(&still_busy, StatusCode::TOO_MANY_REQUESTS, "4");
    assert_eq!(still_busy.headers()["retry-after"], "1");
    assert_eq!(omniai_hits.load(Ordering::SeqCst), 1);
    assert_eq!(zx_hits.load(Ordering::SeqCst), 3);

    // 6. If preferred origin's slot is busy in round 0 and fallback rejects with 400, origin gets one retry once free;
    //    if still busy in round 1, return fallback's upstream 400 cleanly.
    let zx_rt = h.state.runtime.key_runtime(&h.state.runtime.config.load().keys_by_provider[&p_zx][0]);
    let occupied = zx_rt.try_acquire(1).unwrap();
    omniai_hits.store(0, Ordering::SeqCst);
    let still_occupied = h.relay(&key, RESPONSES, json!({
        "model": "gpt-6.3-astra",
        "store": false,
        "input": [
            {"type": "reasoning", "id": "rs_zx", "encrypted_content": valid_fernet},
            {"type": "message", "role": "user", "content": "slot-busy-large-image"}
        ]
    })).await;
    assert_attempts(&still_occupied, StatusCode::BAD_REQUEST, "1");
    assert_eq!(still_occupied.headers()["x-gateway-provider"], "omniai");
    assert_eq!(omniai_hits.load(Ordering::SeqCst), 1);
    drop(occupied);

    // 6b. When the busy preferred origin frees up right after the fallback's 400, round 1 succeeds on 12zx-2.
    let occupied_briefly = zx_rt.try_acquire(1).unwrap();
    omniai_hits.store(0, Ordering::SeqCst);
    zx_hits.store(0, Ordering::SeqCst);
    let slot_req = h.relay(&key, RESPONSES, json!({
        "model": "gpt-6.3-astra",
        "store": false,
        "input": [
            {"type": "reasoning", "id": "rs_zx", "encrypted_content": valid_fernet},
            {"type": "message", "role": "user", "content": "slot-freed-large-image"}
        ]
    }));
    let (slot_recovered, ()) = tokio::join!(slot_req, async {
        slot_hit.notified().await;
        drop(occupied_briefly);
        slot_freed.notify_one();
    });
    assert_attempts(&slot_recovered, StatusCode::OK, "2");
    assert_eq!(slot_recovered.headers()["x-gateway-provider"], "12zx-2");
    assert_eq!(omniai_hits.load(Ordering::SeqCst), 1);
    assert_eq!(zx_hits.load(Ordering::SeqCst), 1);

    // 7. Single-provider route (and all-providers-reject route) return the upstream 400 directly without retrying any provider.
    let p_strict = h.provider("strict-2", &omniai_url, &["strict-k1"], RESPONSES_PROVIDER).await;
    h.attach_to_default_route(&[p_omniai]).await;
    omniai_hits.store(0, Ordering::SeqCst);
    let single = h.relay(&key, RESPONSES, json!({"model": "gpt-6.3-astra", "input": "single-large-image"})).await;
    assert_attempts(&single, StatusCode::BAD_REQUEST, "1");
    assert_eq!(single.headers()["x-gateway-provider"], "omniai");
    assert!(read_json(single, 1024).await["error"]["message"].as_str().unwrap().contains("1048576"));
    assert_eq!(omniai_hits.load(Ordering::SeqCst), 1);

    h.attach_to_default_route(&[p_omniai, p_strict]).await;
    omniai_hits.store(0, Ordering::SeqCst);
    let both_reject = h.relay(&key, RESPONSES, json!({"model": "gpt-6.3-astra", "input": "both-large-image"})).await;
    assert_attempts(&both_reject, StatusCode::BAD_REQUEST, "2");
    assert_eq!(both_reject.headers()["x-gateway-provider"], "strict-2");
    assert_eq!(omniai_hits.load(Ordering::SeqCst), 2);

    // 8. When fallback provider has no usable keys, return omniai's upstream 400 directly (not 502).
    h.update("UPDATE provider_keys SET status='disabled' WHERE provider_id=?", p_strict).await;
    h.state.reload_config().await.unwrap();
    omniai_hits.store(0, Ordering::SeqCst);
    let no_fallback_keys = h.relay(&key, RESPONSES, json!({"model": "gpt-6.3-astra", "input": "no-keys-large-image"})).await;
    assert_attempts(&no_fallback_keys, StatusCode::BAD_REQUEST, "1");
    assert_eq!(no_fallback_keys.headers()["x-gateway-provider"], "omniai");
    assert_eq!(omniai_hits.load(Ordering::SeqCst), 1);
});
