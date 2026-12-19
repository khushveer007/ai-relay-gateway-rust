use std::collections::{BTreeMap, HashMap, HashSet};

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;

use crate::admin::{extract_client_ip, AdminError, AdminResult};
use crate::background::recheck_key;
use crate::crypto::{decrypt_secret, encrypt_secret, key_hint, redact_secret};
use crate::db::models::{
    now_ms, BalanceMode, KeyStatePatch, KeyStatus, KeyStrategy, ProtocolMode, Provider,
    ProviderKey, RecheckMode, WireFormat,
};
use crate::db::{bump_config_version, parse_key_row, parse_provider_row, record_audit};
use crate::domain::error_rules::{escape_literal_regex, validate_status_codes, DROP_LIST_PRIORITY};
use crate::domain::runtime::patch_for_action;
use crate::security::validate_upstream_url;
use crate::state::AppState;
use crate::upstream::NOT_A_MODEL_LIST;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/providers", get(list_providers).post(create_provider))
        .route("/providers/test-connection", post(test_connection))
        .route(
            "/providers/{id}",
            put(update_provider).delete(delete_provider),
        )
        .route("/providers/{id}/fetch-models", post(fetch_provider_models))
        .route("/providers/{id}/keys", post(add_provider_keys))
        .route("/providers/{id}/keys/reorder", post(reorder_provider_keys))
        .route(
            "/providers/{id}/check-balances",
            post(check_provider_balances),
        )
        .route("/providers/{id}/health-check", post(health_check_provider))
        .route(
            "/providers/{id}/circuit/reset",
            post(reset_provider_circuit),
        )
        .route("/keys", get(list_all_keys))
        .route("/keys/{id}", put(update_key).delete(delete_key))
        .route("/keys/{id}/check-balance", post(check_single_balance))
        .route("/keys/{id}/test", post(test_single_key))
        .route("/keys/{id}/recheck", post(recheck_single_key))
}

async fn get_provider_by_id(state: &AppState, id: i64) -> AdminResult<Provider> {
    let row = sqlx::query("SELECT * FROM providers WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AdminError::not_found("provider not found"))?;
    Ok(parse_provider_row(&row))
}

async fn get_key_with_provider(state: &AppState, id: i64) -> AdminResult<(ProviderKey, Provider)> {
    let row = sqlx::query("SELECT * FROM provider_keys WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AdminError::not_found("key not found"))?;
    let key = parse_key_row(&row);
    let provider = get_provider_by_id(state, key.provider_id).await?;
    Ok((key, provider))
}

fn split_raw_keys(val: Option<&Value>) -> Vec<String> {
    let Some(v) = val else {
        return Vec::new();
    };
    if let Some(arr) = v.as_array() {
        return arr
            .iter()
            .filter_map(|x| x.as_str().map(str::trim))
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
    }
    if let Some(s) = v.as_str() {
        return s
            .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .map(str::trim)
            .filter(|x| !x.is_empty())
            .map(str::to_string)
            .collect();
    }
    Vec::new()
}

fn validate_header_map(
    headers: &BTreeMap<String, String>,
) -> AdminResult<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for (k, v) in headers {
        let name = k.trim();
        if name.is_empty() {
            continue;
        }
        if axum::http::header::HeaderName::from_bytes(name.as_bytes()).is_err() {
            return Err(AdminError::bad(format!(
                "extra_headers.{name} is not a valid HTTP header name"
            )));
        }
        out.insert(name.to_string(), v.trim().to_string());
    }
    Ok(out)
}

#[derive(Debug)]
struct ParsedDropList {
    touched: bool,
    codes: String,
    message: Option<String>,
}

fn parse_drop_list(
    codes: Option<&Option<String>>,
    message: Option<&Option<String>>,
) -> AdminResult<ParsedDropList> {
    let touched = codes.is_some() || message.is_some();
    if !touched {
        return Ok(ParsedDropList {
            touched: false,
            codes: String::new(),
            message: None,
        });
    }
    let codes_str = codes.and_then(|o| o.as_deref()).unwrap_or("");
    let msg_str = message.and_then(|o| o.as_deref()).unwrap_or("").trim();
    if codes_str.len() > 100 {
        return Err(AdminError::bad("drop_codes is too long"));
    }
    if msg_str.len() > 200 {
        return Err(AdminError::bad("drop_message is too long"));
    }
    let normalized = validate_status_codes(codes_str, 400, 599).map_err(AdminError::bad)?;
    if normalized.is_empty() {
        if !msg_str.is_empty() {
            return Err(AdminError::bad(
                "Add a status code to use this drop message.",
            ));
        }
        return Ok(ParsedDropList {
            touched: true,
            codes: String::new(),
            message: None,
        });
    }
    Ok(ParsedDropList {
        touched: true,
        codes: normalized,
        message: if msg_str.is_empty() {
            None
        } else {
            Some(msg_str.to_string())
        },
    })
}

async fn apply_drop_list_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    provider_id: i64,
    dl: &ParsedDropList,
) -> Result<(), sqlx::Error> {
    if !dl.touched {
        return Ok(());
    }
    if dl.codes.is_empty() {
        sqlx::query("DELETE FROM error_rules WHERE provider_id = ? AND origin = 'drop_list'")
            .bind(provider_id)
            .execute(&mut **tx)
            .await?;
        return Ok(());
    }
    let pattern = dl.message.as_deref().map(escape_literal_regex);
    let updated = sqlx::query(
        "UPDATE error_rules SET status_codes = ?, body_regex = ?, note = ?, enabled = 1
          WHERE provider_id = ? AND origin = 'drop_list'",
    )
    .bind(&dl.codes)
    .bind(&pattern)
    .bind(&dl.message)
    .bind(provider_id)
    .execute(&mut **tx)
    .await?;
    if updated.rows_affected() == 0 {
        sqlx::query(
            "INSERT INTO error_rules (provider_id, priority, status_codes, body_regex, action, cooldown_s, note, enabled, origin)
             VALUES (?, ?, ?, ?, 'INVALID_KEY', NULL, ?, 1, 'drop_list')",
        )
        .bind(provider_id)
        .bind(DROP_LIST_PRIORITY)
        .bind(&dl.codes)
        .bind(&pattern)
        .bind(&dl.message)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

async fn list_providers(State(state): State<AppState>) -> AdminResult<impl IntoResponse> {
    let cfg = state.runtime.config.load_full();
    let now = now_ms();

    let drop_rows = sqlx::query(
        "SELECT provider_id, status_codes, note FROM error_rules WHERE origin = 'drop_list' AND provider_id IS NOT NULL",
    )
    .fetch_all(&state.db)
    .await?;
    let mut drop_by_provider: HashMap<i64, (String, String)> = HashMap::new();
    for r in drop_rows {
        let pid: i64 = r.get("provider_id");
        let codes: String = r.get("status_codes");
        let note: Option<String> = r.get("note");
        drop_by_provider.insert(pid, (codes, note.unwrap_or_default()));
    }

    let mut providers_vec: Vec<&Provider> = cfg.providers.values().collect();
    providers_vec.sort_by_key(|p| p.id);

    let providers: Vec<Value> = providers_vec
        .into_iter()
        .map(|p| {
            let keys: Vec<Value> = cfg
                .keys_by_provider
                .get(&p.id)
                .map(|list| {
                    list.iter()
                        .map(|k| {
                            let kr = state.runtime.key_runtime(k);
                            let in_flight = kr.in_flight.load(std::sync::atomic::Ordering::Relaxed);
                            let mut v = serde_json::to_value(k).unwrap_or(Value::Null);
                            if let Some(obj) = v.as_object_mut() {
                                obj.insert("in_flight".into(), json!(in_flight));
                            }
                            v
                        })
                        .collect()
                })
                .unwrap_or_default();

            let routes: Vec<String> = cfg
                .routes
                .iter()
                .filter(|r| r.provider_ids.contains(&p.id))
                .map(|r| r.name.clone())
                .collect();
            let (drop_codes, drop_message) =
                drop_by_provider.get(&p.id).cloned().unwrap_or_default();
            let circuit = state.runtime.provider_circuit(p.id).snapshot(p.id, now);

            let mut v = serde_json::to_value(p).unwrap_or(Value::Null);
            if let Some(obj) = v.as_object_mut() {
                obj.insert("keys".into(), Value::Array(keys));
                obj.insert("routes".into(), json!(routes));
                obj.insert("drop_codes".into(), json!(drop_codes));
                obj.insert("drop_message".into(), json!(drop_message));
                obj.insert(
                    "circuit".into(),
                    serde_json::to_value(circuit).unwrap_or(Value::Null),
                );
            }
            v
        })
        .collect();

    Ok(Json(json!({ "providers": providers })))
}

#[derive(Debug, Deserialize)]
struct ProviderUpsertBody {
    name: Option<String>,
    provider_type: Option<String>,
    base_url: Option<String>,
    formats: Option<Vec<WireFormat>>,
    protocol_mode: Option<ProtocolMode>,
    key_strategy: Option<KeyStrategy>,
    model_map: Option<BTreeMap<String, String>>,
    model_allowlist: Option<bool>,
    balance_mode: Option<BalanceMode>,
    balance_path: Option<Option<String>>,
    balance_field: Option<Option<String>>,
    balance_divisor: Option<f64>,
    recheck_mode: Option<RecheckMode>,
    recheck_hours: Option<f64>,
    test_model: Option<Option<String>>,
    parse_usage: Option<bool>,
    supports_streaming: Option<bool>,
    timeout_ms: Option<i64>,
    stream_idle_timeout_ms: Option<i64>,
    max_concurrency: Option<i64>,
    cb_failure_threshold: Option<i64>,
    cb_cooldown_s: Option<i64>,
    extra_headers: Option<BTreeMap<String, String>>,
    enabled: Option<bool>,
    drop_codes: Option<Option<String>>,
    drop_message: Option<Option<String>>,
    keys: Option<Value>,
    alias_prefix: Option<String>,
    add_to_default: Option<bool>,
}

async fn create_provider(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ProviderUpsertBody>,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    let name = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 80)
        .ok_or_else(|| AdminError::bad("name is required (max 80 chars)"))?
        .to_string();
    let raw_url = body
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 300)
        .ok_or_else(|| AdminError::bad("base_url is required"))?;
    let base_url = validate_upstream_url(raw_url, state.config.allow_private_upstreams)
        .map_err(|e| AdminError::bad(e.to_string()))?;

    let formats = body.formats.unwrap_or_else(|| WireFormat::ALL.to_vec());
    if formats.is_empty() {
        return Err(AdminError::bad("formats must not be empty"));
    }
    let extra_headers = validate_header_map(&body.extra_headers.unwrap_or_default())?;
    let dl = parse_drop_list(body.drop_codes.as_ref(), body.drop_message.as_ref())?;

    let provider_type = body
        .provider_type
        .unwrap_or_else(|| "relay".to_string())
        .trim()
        .to_string();
    let protocol_mode = body.protocol_mode.unwrap_or(ProtocolMode::Passthrough);
    let key_strategy = body.key_strategy.unwrap_or(KeyStrategy::Sequential);
    let model_map = body.model_map.unwrap_or_default();
    let model_allowlist = body.model_allowlist.unwrap_or(false);
    let balance_mode = body.balance_mode.unwrap_or(BalanceMode::Standard);
    let balance_path = body
        .balance_path
        .flatten()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let balance_field = body
        .balance_field
        .flatten()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let balance_divisor = body.balance_divisor.unwrap_or(1.0).clamp(1e-9, 1e12);
    let recheck_mode = body.recheck_mode.unwrap_or(RecheckMode::Auto);
    let recheck_hours = body.recheck_hours.unwrap_or(6.0).clamp(0.25, 720.0);
    let test_model = body
        .test_model
        .flatten()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let parse_usage = body.parse_usage.unwrap_or(true);
    let supports_streaming = body.supports_streaming.unwrap_or(true);
    let timeout_ms = body.timeout_ms.unwrap_or(60_000).clamp(1_000, 300_000);
    let stream_idle_timeout_ms = body
        .stream_idle_timeout_ms
        .unwrap_or(90_000)
        .clamp(5_000, 600_000);
    let max_concurrency = body.max_concurrency.unwrap_or(0).clamp(0, 10_000);
    let cb_failure_threshold = body.cb_failure_threshold.unwrap_or(0).clamp(0, 100);
    let cb_cooldown_s = body.cb_cooldown_s.unwrap_or(60).clamp(5, 3600);
    let enabled = body.enabled.unwrap_or(true);

    let raw_keys = split_raw_keys(body.keys.as_ref());
    let mut seen = HashSet::new();
    let fresh_keys: Vec<String> = raw_keys
        .iter()
        .filter(|k| seen.insert((*k).clone()))
        .cloned()
        .collect();
    let dupes = raw_keys.len() - fresh_keys.len();
    let alias_prefix = body
        .alias_prefix
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(40).collect::<String>());

    let mut tx = state.db.begin().await?;
    let res = sqlx::query(
        "INSERT INTO providers (
            name, provider_type, base_url, formats, protocol_mode, key_strategy,
            model_map, model_allowlist, balance_mode, balance_path, balance_field,
            balance_divisor, recheck_mode, recheck_hours, test_model, parse_usage,
            supports_streaming, timeout_ms, stream_idle_timeout_ms, max_concurrency,
            cb_failure_threshold, cb_cooldown_s, extra_headers, enabled
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&name)
    .bind(&provider_type)
    .bind(&base_url)
    .bind(serde_json::to_string(&formats).unwrap())
    .bind(protocol_mode.as_str())
    .bind(key_strategy.as_str())
    .bind(serde_json::to_string(&model_map).unwrap())
    .bind(if model_allowlist { 1i64 } else { 0i64 })
    .bind(balance_mode.as_str())
    .bind(&balance_path)
    .bind(&balance_field)
    .bind(balance_divisor)
    .bind(recheck_mode.as_str())
    .bind(recheck_hours)
    .bind(&test_model)
    .bind(if parse_usage { 1i64 } else { 0i64 })
    .bind(if supports_streaming { 1i64 } else { 0i64 })
    .bind(timeout_ms)
    .bind(stream_idle_timeout_ms)
    .bind(max_concurrency)
    .bind(cb_failure_threshold)
    .bind(cb_cooldown_s)
    .bind(serde_json::to_string(&extra_headers).unwrap())
    .bind(if enabled { 1i64 } else { 0i64 })
    .execute(&mut *tx)
    .await?;

    let provider_id = res.last_insert_rowid();

    for (idx, k) in fresh_keys.iter().enumerate() {
        let alias = alias_prefix
            .as_ref()
            .map(|p| format!("{p} {}", idx + 1))
            .unwrap_or_default();
        let enc = encrypt_secret(k, state.config.encryption_key.as_str())?;
        let hint = key_hint(k);
        sqlx::query(
            "INSERT INTO provider_keys (provider_id, alias, key_enc, key_hint, priority)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(provider_id)
        .bind(&alias)
        .bind(&enc)
        .bind(&hint)
        .bind(idx as i64)
        .execute(&mut *tx)
        .await?;
    }

    if body.add_to_default.unwrap_or(true) {
        if let Some(def_route_id) =
            sqlx::query_scalar::<_, i64>("SELECT id FROM routes WHERE is_default = 1 LIMIT 1")
                .fetch_optional(&mut *tx)
                .await?
        {
            sqlx::query(
                "INSERT OR IGNORE INTO route_providers (route_id, provider_id, position)
                 VALUES (?, ?, (SELECT COALESCE(MAX(position), -1) + 1 FROM route_providers WHERE route_id = ?))",
            )
            .bind(def_route_id)
            .bind(provider_id)
            .bind(def_route_id)
            .execute(&mut *tx)
            .await?;
        }
    }

    apply_drop_list_tx(&mut tx, provider_id, &dl).await?;
    bump_config_version(&mut tx).await?;
    tx.commit().await?;

    state.reload_config().await?;
    record_audit(
        &state.db,
        Some(&ip),
        "provider.create",
        Some("provider"),
        Some(&provider_id.to_string()),
        &format!("created provider '{name}' with {} keys", fresh_keys.len()),
        "ok",
    )
    .await;

    let mut fetched_models: Option<Vec<String>> = None;
    let mut models_error: Option<String> = None;
    if let Some(first_key) = fresh_keys.first() {
        match state
            .upstream
            .fetch_models(&base_url, &extra_headers, first_key, false)
            .await
        {
            Ok(models) => {
                let _ = sqlx::query(
                    "UPDATE providers SET models = ?, models_fetched_at = ? WHERE id = ?",
                )
                .bind(serde_json::to_string(&models).unwrap_or_else(|_| "[]".into()))
                .bind(now_ms())
                .bind(provider_id)
                .execute(&state.db)
                .await;
                let _ = state.reload_config().await;
                fetched_models = Some(models);
            }
            Err(e) => {
                models_error = Some(redact_secret(&e.to_string(), first_key));
            }
        }
    }

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": provider_id,
            "keys": { "added": fresh_keys.len(), "duplicates": dupes },
            "models": fetched_models,
            "models_error": models_error
        })),
    ))
}

async fn update_provider(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(body): Json<ProviderUpsertBody>,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    let existing = get_provider_by_id(&state, id).await?;

    let name = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 80)
        .map(str::to_string)
        .unwrap_or(existing.name);
    let base_url = match body.base_url.as_deref() {
        Some(raw) => validate_upstream_url(raw, state.config.allow_private_upstreams)
            .map_err(|e| AdminError::bad(e.to_string()))?,
        None => existing.base_url,
    };
    let formats = body.formats.unwrap_or(existing.formats);
    if formats.is_empty() {
        return Err(AdminError::bad("formats must not be empty"));
    }
    let extra_headers = match body.extra_headers {
        Some(m) => validate_header_map(&m)?,
        None => existing.extra_headers,
    };
    let dl = parse_drop_list(body.drop_codes.as_ref(), body.drop_message.as_ref())?;

    let provider_type = body.provider_type.unwrap_or(existing.provider_type);
    let protocol_mode = body.protocol_mode.unwrap_or(existing.protocol_mode);
    let key_strategy = body.key_strategy.unwrap_or(existing.key_strategy);
    let model_map = body.model_map.unwrap_or(existing.model_map);
    let model_allowlist = body.model_allowlist.unwrap_or(existing.model_allowlist);
    let balance_mode = body.balance_mode.unwrap_or(existing.balance_mode);
    let balance_path = match body.balance_path {
        Some(v) => v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        None => existing.balance_path,
    };
    let balance_field = match body.balance_field {
        Some(v) => v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        None => existing.balance_field,
    };
    let balance_divisor = body
        .balance_divisor
        .unwrap_or(existing.balance_divisor)
        .clamp(1e-9, 1e12);
    let recheck_mode = body.recheck_mode.unwrap_or(existing.recheck_mode);
    let recheck_hours = body
        .recheck_hours
        .unwrap_or(existing.recheck_hours)
        .clamp(0.25, 720.0);
    let test_model = match body.test_model {
        Some(v) => v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        None => existing.test_model,
    };
    let parse_usage = body.parse_usage.unwrap_or(existing.parse_usage);
    let supports_streaming = body
        .supports_streaming
        .unwrap_or(existing.supports_streaming);
    let timeout_ms = body
        .timeout_ms
        .unwrap_or(existing.timeout_ms)
        .clamp(1_000, 300_000);
    let stream_idle_timeout_ms = body
        .stream_idle_timeout_ms
        .unwrap_or(existing.stream_idle_timeout_ms)
        .clamp(5_000, 600_000);
    let max_concurrency = body
        .max_concurrency
        .unwrap_or(existing.max_concurrency)
        .clamp(0, 10_000);
    let cb_failure_threshold = body
        .cb_failure_threshold
        .unwrap_or(existing.cb_failure_threshold)
        .clamp(0, 100);
    let cb_cooldown_s = body
        .cb_cooldown_s
        .unwrap_or(existing.cb_cooldown_s)
        .clamp(5, 3600);
    let enabled = body.enabled.unwrap_or(existing.enabled);

    let mut tx = state.db.begin().await?;
    sqlx::query(
        "UPDATE providers SET
            name = ?, provider_type = ?, base_url = ?, formats = ?, protocol_mode = ?,
            key_strategy = ?, model_map = ?, model_allowlist = ?, balance_mode = ?,
            balance_path = ?, balance_field = ?, balance_divisor = ?, recheck_mode = ?,
            recheck_hours = ?, test_model = ?, parse_usage = ?, supports_streaming = ?,
            timeout_ms = ?, stream_idle_timeout_ms = ?, max_concurrency = ?,
            cb_failure_threshold = ?, cb_cooldown_s = ?, extra_headers = ?, enabled = ?
          WHERE id = ?",
    )
    .bind(&name)
    .bind(&provider_type)
    .bind(&base_url)
    .bind(serde_json::to_string(&formats).unwrap())
    .bind(protocol_mode.as_str())
    .bind(key_strategy.as_str())
    .bind(serde_json::to_string(&model_map).unwrap())
    .bind(if model_allowlist { 1i64 } else { 0i64 })
    .bind(balance_mode.as_str())
    .bind(&balance_path)
    .bind(&balance_field)
    .bind(balance_divisor)
    .bind(recheck_mode.as_str())
    .bind(recheck_hours)
    .bind(&test_model)
    .bind(if parse_usage { 1i64 } else { 0i64 })
    .bind(if supports_streaming { 1i64 } else { 0i64 })
    .bind(timeout_ms)
    .bind(stream_idle_timeout_ms)
    .bind(max_concurrency)
    .bind(cb_failure_threshold)
    .bind(cb_cooldown_s)
    .bind(serde_json::to_string(&extra_headers).unwrap())
    .bind(if enabled { 1i64 } else { 0i64 })
    .bind(id)
    .execute(&mut *tx)
    .await?;

    apply_drop_list_tx(&mut tx, id, &dl).await?;
    bump_config_version(&mut tx).await?;
    tx.commit().await?;

    state.reload_config().await?;
    record_audit(
        &state.db,
        Some(&ip),
        "provider.update",
        Some("provider"),
        Some(&id.to_string()),
        &format!("updated provider '{name}'"),
        "ok",
    )
    .await;

    Ok(Json(json!({ "ok": true })))
}

async fn delete_provider(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM provider_keys WHERE provider_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM route_providers WHERE provider_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM error_rules WHERE provider_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM providers WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    bump_config_version(&mut tx).await?;
    tx.commit().await?;

    state.reload_config().await?;
    record_audit(
        &state.db,
        Some(&ip),
        "provider.delete",
        Some("provider"),
        Some(&id.to_string()),
        &format!("deleted provider id={id}"),
        "ok",
    )
    .await;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Debug, Deserialize)]
struct TestConnectionBody {
    base_url: String,
    extra_headers: Option<BTreeMap<String, String>>,
    keys: Option<Value>,
    provider_id: Option<i64>,
}

async fn test_connection(
    State(state): State<AppState>,
    Json(body): Json<TestConnectionBody>,
) -> AdminResult<impl IntoResponse> {
    let base_url = validate_upstream_url(&body.base_url, state.config.allow_private_upstreams)
        .map_err(|e| AdminError::bad(e.to_string()))?;
    let extra = validate_header_map(&body.extra_headers.unwrap_or_default())?;

    let mut api_key = split_raw_keys(body.keys.as_ref()).into_iter().next();
    if api_key.is_none() {
        if let Some(pid) = body.provider_id {
            let row = sqlx::query(
                "SELECT * FROM provider_keys WHERE provider_id = ? ORDER BY (status = 'active') DESC, priority LIMIT 1",
            )
            .bind(pid)
            .fetch_optional(&state.db)
            .await?;
            if let Some(r) = row {
                let k = parse_key_row(&r);
                api_key = Some(
                    decrypt_secret(&k.key_enc, state.config.encryption_key.as_str())?
                        .as_str()
                        .to_string(),
                );
            }
        }
    }
    let Some(api_key) = api_key else {
        return Err(AdminError::bad("no key to test with"));
    };

    let t0 = std::time::Instant::now();
    match state
        .upstream
        .fetch_models(&base_url, &extra, &api_key, true)
        .await
    {
        Ok(models) => Ok(Json(json!({
            "ok": true,
            "count": models.len(),
            "ms": t0.elapsed().as_millis() as u64
        }))),
        Err(e) => {
            let raw = redact_secret(&e.to_string(), &api_key);
            let msg: String = raw.chars().take(300).collect();
            let ms = t0.elapsed().as_millis() as u64;
            if msg.starts_with("not JSON:") {
                return Ok(Json(json!({
                    "ok": false,
                    "status": 200,
                    "message": format!("{NOT_A_MODEL_LIST}. The base URL may point at a web page"),
                    "ms": ms
                })));
            }
            if let Some(rest) = msg.strip_prefix("HTTP ") {
                if let Some((code_s, detail)) = rest.split_once(": ") {
                    if let Ok(code) = code_s.parse::<u16>() {
                        return Ok(Json(json!({
                            "ok": false,
                            "status": code,
                            "message": detail,
                            "ms": ms
                        })));
                    }
                }
            }
            Ok(Json(json!({
                "ok": false,
                "status": 0,
                "message": msg,
                "ms": ms
            })))
        }
    }
}

async fn fetch_provider_models(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AdminResult<impl IntoResponse> {
    let provider = get_provider_by_id(&state, id).await?;
    let row = sqlx::query(
        "SELECT * FROM provider_keys WHERE provider_id = ? ORDER BY (status = 'active') DESC, priority LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AdminError::bad("add at least one API key before fetching models"))?;
    let key = parse_key_row(&row);
    let plain = decrypt_secret(&key.key_enc, state.config.encryption_key.as_str())?;

    let models = state
        .upstream
        .fetch_models(
            &provider.base_url,
            &provider.extra_headers,
            plain.as_str(),
            false,
        )
        .await
        .map_err(|e| AdminError {
            status: StatusCode::BAD_GATEWAY,
            message: format!(
                "could not fetch models: {}",
                redact_secret(&e.to_string(), plain.as_str())
            ),
        })?;

    let mut tx = state.db.begin().await?;
    sqlx::query("UPDATE providers SET models = ?, models_fetched_at = ? WHERE id = ?")
        .bind(serde_json::to_string(&models).unwrap())
        .bind(now_ms())
        .bind(id)
        .execute(&mut *tx)
        .await?;
    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    state.reload_config().await?;

    Ok(Json(json!({ "models": models })))
}

#[derive(Debug, Deserialize)]
struct AddKeysBody {
    keys: Value,
    alias_prefix: Option<String>,
    weight: Option<i64>,
    max_concurrency: Option<i64>,
}

async fn add_provider_keys(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(body): Json<AddKeysBody>,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    let provider = get_provider_by_id(&state, id).await?;
    let raw_keys = split_raw_keys(Some(&body.keys));
    if raw_keys.is_empty() {
        return Err(AdminError::bad("no keys provided"));
    }

    let existing_rows =
        sqlx::query("SELECT key_enc, priority FROM provider_keys WHERE provider_id = ?")
            .bind(id)
            .fetch_all(&state.db)
            .await?;
    let mut existing = HashSet::new();
    let mut max_prio: i64 = -1;
    for r in existing_rows {
        let p: i64 = r.get("priority");
        if p > max_prio {
            max_prio = p;
        }
        let enc: String = r.get("key_enc");
        if let Ok(plain) = decrypt_secret(&enc, state.config.encryption_key.as_str()) {
            existing.insert(plain.as_str().to_string());
        }
    }

    let mut seen = HashSet::new();
    let fresh: Vec<String> = raw_keys
        .iter()
        .filter(|k| seen.insert((*k).clone()) && !existing.contains(*k))
        .cloned()
        .collect();
    let dupes = raw_keys.len() - fresh.len();

    let weight = body.weight.unwrap_or(1).clamp(1, 1000);
    let max_conc = body.max_concurrency.map(|v| v.clamp(0, 10_000));
    let alias_prefix = body
        .alias_prefix
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(40).collect::<String>());

    if !fresh.is_empty() {
        let mut tx = state.db.begin().await?;
        for (idx, k) in fresh.iter().enumerate() {
            let prio = max_prio + 1 + idx as i64;
            let alias = alias_prefix
                .as_ref()
                .map(|p| format!("{p} {}", prio + 1))
                .unwrap_or_default();
            let enc = encrypt_secret(k, state.config.encryption_key.as_str())?;
            sqlx::query(
                "INSERT INTO provider_keys (provider_id, alias, key_enc, key_hint, priority, weight, max_concurrency)
                 VALUES (?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(id)
            .bind(&alias)
            .bind(&enc)
            .bind(key_hint(k))
            .bind(prio)
            .bind(weight)
            .bind(max_conc)
            .execute(&mut *tx)
            .await?;
        }
        bump_config_version(&mut tx).await?;
        tx.commit().await?;
        state.reload_config().await?;
        record_audit(
            &state.db,
            Some(&ip),
            "key.add",
            Some("provider"),
            Some(&id.to_string()),
            &format!("added {} keys to provider '{}'", fresh.len(), provider.name),
            "ok",
        )
        .await;
    }

    let mut models: Option<Vec<String>> = None;
    if provider.models.is_empty() && !fresh.is_empty() {
        if let Ok(m) = state
            .upstream
            .fetch_models(
                &provider.base_url,
                &provider.extra_headers,
                &fresh[0],
                false,
            )
            .await
        {
            let _ =
                sqlx::query("UPDATE providers SET models = ?, models_fetched_at = ? WHERE id = ?")
                    .bind(serde_json::to_string(&m).unwrap())
                    .bind(now_ms())
                    .bind(id)
                    .execute(&state.db)
                    .await;
            let _ = state.reload_config().await;
            models = Some(m);
        }
    }

    Ok(Json(json!({
        "added": fresh.len(),
        "duplicates": dupes,
        "models": models
    })))
}

#[derive(Debug, Deserialize)]
struct ReorderKeysBody {
    ids: Vec<i64>,
}

async fn reorder_provider_keys(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<ReorderKeysBody>,
) -> AdminResult<impl IntoResponse> {
    let mut tx = state.db.begin().await?;
    for (idx, kid) in body.ids.iter().enumerate() {
        sqlx::query("UPDATE provider_keys SET priority = ? WHERE id = ? AND provider_id = ?")
            .bind(idx as i64)
            .bind(kid)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    state.reload_config().await?;
    Ok(Json(json!({ "ok": true })))
}

async fn check_provider_balances(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AdminResult<impl IntoResponse> {
    let provider = get_provider_by_id(&state, id).await?;
    let rows =
        sqlx::query("SELECT * FROM provider_keys WHERE provider_id = ? ORDER BY priority LIMIT 25")
            .bind(id)
            .fetch_all(&state.db)
            .await?;

    let mut results = Vec::with_capacity(rows.len());
    for row in rows {
        let key = parse_key_row(&row);
        if key.status == KeyStatus::Invalid {
            results.push(json!({
                "key_id": key.id,
                "supported": false,
                "balance": null,
                "error": "Key is dropped."
            }));
            continue;
        }
        let r = state
            .upstream
            .check_balance(&provider, &key, state.config.encryption_key.as_str())
            .await;
        let _ = sqlx::query(
            "UPDATE provider_keys SET balance = COALESCE(?, balance), balance_checked_at = ? WHERE id = ? AND status != 'invalid'",
        )
        .bind(r.balance)
        .bind(now_ms())
        .bind(key.id)
        .execute(&state.db)
        .await;
        results.push(json!({
            "key_id": key.id,
            "supported": r.supported,
            "balance": r.balance,
            "error": r.error
        }));
    }
    let _ = state.reload_config().await;
    Ok(Json(json!({ "results": results })))
}

async fn health_check_provider(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AdminResult<impl IntoResponse> {
    let provider = get_provider_by_id(&state, id).await?;
    let row = sqlx::query(
        "SELECT * FROM provider_keys WHERE provider_id = ? ORDER BY (status = 'active') DESC, priority LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AdminError::bad("provider has no API keys"))?;
    let key = parse_key_row(&row);
    let plain = decrypt_secret(&key.key_enc, state.config.encryption_key.as_str())?;
    let probe = state.upstream.health_probe(&provider, plain.as_str()).await;

    let status_str = if probe.healthy {
        "healthy"
    } else {
        "unhealthy"
    };
    let err_opt = if probe.healthy {
        None
    } else {
        Some(probe.detail.clone())
    };
    sqlx::query(
        "UPDATE providers SET health_status = ?, last_health_check_at = ?, last_health_error = ? WHERE id = ?",
    )
    .bind(status_str)
    .bind(now_ms())
    .bind(&err_opt)
    .bind(id)
    .execute(&state.db)
    .await?;

    if probe.healthy {
        state
            .runtime
            .provider_circuit(id)
            .record_success(probe.ms as f64);
    }
    let _ = state.reload_config().await;
    Ok(Json(probe))
}

async fn reset_provider_circuit(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    let _ = get_provider_by_id(&state, id).await?;
    state.runtime.provider_circuit(id).reset();
    record_audit(
        &state.db,
        Some(&ip),
        "provider.circuit_reset",
        Some("provider"),
        Some(&id.to_string()),
        &format!("reset circuit breaker for provider id={id}"),
        "ok",
    )
    .await;
    Ok(Json(json!({ "ok": true })))
}

async fn list_all_keys(State(state): State<AppState>) -> AdminResult<impl IntoResponse> {
    let cfg = state.runtime.config.load_full();
    let mut keys_out = Vec::new();
    let mut pids: Vec<i64> = cfg.providers.keys().copied().collect();
    pids.sort();
    for pid in pids {
        let Some(p) = cfg.providers.get(&pid) else {
            continue;
        };
        if let Some(list) = cfg.keys_by_provider.get(&pid) {
            for k in list {
                let kr = state.runtime.key_runtime(k);
                let in_flight = kr.in_flight.load(std::sync::atomic::Ordering::Relaxed);
                let mut v = serde_json::to_value(k).unwrap_or(Value::Null);
                if let Some(obj) = v.as_object_mut() {
                    obj.insert("provider_name".into(), json!(p.name));
                    obj.insert("in_flight".into(), json!(in_flight));
                }
                keys_out.push(v);
            }
        }
    }
    Ok(Json(json!({ "keys": keys_out })))
}

#[derive(Debug, Deserialize)]
struct UpdateKeyBody {
    alias: Option<String>,
    status: Option<String>,
    weight: Option<i64>,
    max_concurrency: Option<Option<i64>>,
    priority: Option<i64>,
}

async fn update_key(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(body): Json<UpdateKeyBody>,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    let (key, _provider) = get_key_with_provider(&state, id).await?;

    if body.alias.is_some()
        || body.weight.is_some()
        || body.max_concurrency.is_some()
        || body.priority.is_some()
    {
        let alias = body
            .alias
            .map(|s| s.trim().chars().take(60).collect::<String>())
            .unwrap_or(key.alias.clone());
        let weight = body.weight.unwrap_or(key.weight).clamp(1, 1000);
        let max_conc = match body.max_concurrency {
            Some(v) => v.map(|n| n.clamp(0, 10_000)),
            None => key.max_concurrency,
        };
        let priority = body.priority.unwrap_or(key.priority);

        let mut tx = state.db.begin().await?;
        sqlx::query(
            "UPDATE provider_keys SET alias = ?, weight = ?, max_concurrency = ?, priority = ? WHERE id = ?",
        )
        .bind(&alias)
        .bind(weight)
        .bind(max_conc)
        .bind(priority)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        bump_config_version(&mut tx).await?;
        tx.commit().await?;
    }

    if let Some(ref st) = body.status {
        match st.as_str() {
            "active" => {
                // Explicit Re-enable forces dropped/disabled keys back to active
                state
                    .apply_key_patch(&key, KeyStatePatch::active(), true)
                    .await?;
            }
            "disabled" => {
                state
                    .apply_key_patch(
                        &key,
                        KeyStatePatch {
                            status: KeyStatus::Disabled,
                            status_reason: Some("disabled manually".to_string()),
                            status_code: None,
                            cooldown_until: None,
                            next_recheck_at: None,
                        },
                        false,
                    )
                    .await?;
            }
            _ => return Err(AdminError::bad("status must be \"active\" or \"disabled\"")),
        }
    }

    state.reload_config().await?;
    record_audit(
        &state.db,
        Some(&ip),
        "key.update",
        Some("provider_key"),
        Some(&id.to_string()),
        &format!("updated key id={id}"),
        "ok",
    )
    .await;
    Ok(Json(json!({ "ok": true })))
}

async fn delete_key(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM provider_keys WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    state.reload_config().await?;
    record_audit(
        &state.db,
        Some(&ip),
        "key.delete",
        Some("provider_key"),
        Some(&id.to_string()),
        &format!("deleted key id={id}"),
        "ok",
    )
    .await;
    Ok(Json(json!({ "ok": true })))
}

async fn check_single_balance(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AdminResult<impl IntoResponse> {
    let (key, provider) = get_key_with_provider(&state, id).await?;
    if key.status == KeyStatus::Invalid {
        return Ok(Json(json!({
            "supported": false,
            "balance": null,
            "error": "Key is dropped."
        })));
    }
    let r = state
        .upstream
        .check_balance(&provider, &key, state.config.encryption_key.as_str())
        .await;
    sqlx::query(
        "UPDATE provider_keys SET balance = COALESCE(?, balance), balance_checked_at = ? WHERE id = ? AND status != 'invalid'",
    )
    .bind(r.balance)
    .bind(now_ms())
    .bind(key.id)
    .execute(&state.db)
    .await?;
    let _ = state.reload_config().await;
    Ok(Json(serde_json::to_value(r).unwrap()))
}

async fn test_single_key(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AdminResult<impl IntoResponse> {
    let (key, provider) = get_key_with_provider(&state, id).await?;
    let status_before = key.status;
    let cfg = state.runtime.config.load_full();
    let r = state
        .upstream
        .test_key(
            &provider,
            &key,
            &cfg.rules,
            state.config.encryption_key.as_str(),
        )
        .await;

    if !status_before.is_protected() {
        if r.ok && status_before != KeyStatus::Active {
            let _ = state
                .apply_key_patch(&key, KeyStatePatch::active(), false)
                .await;
        } else if !r.ok {
            if let Some(ref cls) = r.cls {
                if let Some(patch) = patch_for_action(
                    &provider,
                    cls.action,
                    &cls.reason,
                    cls.cooldown_s,
                    r.status,
                    now_ms(),
                ) {
                    let _ = state.apply_key_patch(&key, patch, false).await;
                }
            }
        }
    }

    let mut v = serde_json::to_value(&r).unwrap_or(Value::Null);
    if let Some(obj) = v.as_object_mut() {
        obj.insert("key_status".into(), json!(status_before));
    }
    Ok(Json(v))
}

async fn recheck_single_key(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AdminResult<impl IntoResponse> {
    let (key, provider) = get_key_with_provider(&state, id).await?;
    let outcome = recheck_key(&state, &provider, &key).await;
    Ok(Json(outcome))
}
