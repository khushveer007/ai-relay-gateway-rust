use super::{commit_config, delete_config, nonempty, ok, AdminError, AdminResult, Audit, JsonResult};
use crate::background::recheck_key;
use crate::crypto::{decrypt_secret, encrypt_secret, key_hint, redact_secret};
use crate::db::models::{now_ms, BalanceMode, KeyStatePatch, KeyStatus, KeyStrategy, ProtocolMode, Provider, ProviderKey, RecheckMode, WireFormat};
use crate::db::{bump_config_version, parse_key_row, parse_provider_row};
use crate::domain::error_rules::{escape_literal_regex, validate_status_codes, DROP_LIST_PRIORITY};
use crate::domain::runtime::patch_for_action;
use crate::security::validate_upstream_url;
use crate::state::AppState;
use crate::upstream::{BalanceResult, NOT_A_MODEL_LIST};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;
use std::collections::{BTreeMap, HashMap, HashSet};
use zeroize::Zeroizing;
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/providers", get(list_providers).post(save_provider))
        .route("/providers/test-connection", post(test_connection))
        .route("/providers/{id}", put(save_provider).delete(delete_provider))
        .route("/providers/{id}/fetch-models", post(fetch_provider_models))
        .route("/providers/{id}/keys", post(add_provider_keys))
        .route("/providers/{id}/keys/reorder", post(reorder_provider_keys))
        .route("/providers/{id}/check-balances", post(check_provider_balances))
        .route("/providers/{id}/health-check", post(health_check_provider))
        .route("/providers/{id}/circuit/reset", post(reset_provider_circuit))
        .route("/keys", get(list_all_keys))
        .route("/keys/{id}", put(update_key).delete(delete_key))
        .route("/keys/{id}/check-balance", post(check_single_balance))
        .route("/keys/{id}/test", post(test_single_key))
        .route("/keys/{id}/recheck", post(recheck_single_key))
}

async fn get_provider_by_id(state: &AppState, id: i64) -> AdminResult<Provider> {
    let row = sqlx::query("SELECT * FROM providers WHERE id = ?").bind(id).fetch_optional(&state.db).await?.ok_or_else(|| AdminError::not_found("provider not found"))?;
    Ok(parse_provider_row(&row))
}
async fn get_key_with_provider(state: &AppState, id: i64) -> AdminResult<(ProviderKey, Provider)> {
    let row = sqlx::query("SELECT * FROM provider_keys WHERE id = ?").bind(id).fetch_optional(&state.db).await?.ok_or_else(|| AdminError::not_found("key not found"))?;
    let key = parse_key_row(&row);
    let provider = get_provider_by_id(state, key.provider_id).await?;
    Ok((key, provider))
}
fn split_raw_keys(val: Option<&Value>) -> Vec<String> {
    let Some(v) = val else { return Vec::new() };
    if let Some(arr) = v.as_array() {
        return arr.iter().filter_map(|x| x.as_str().map(str::trim)).filter(|s| !s.is_empty()).map(str::to_string).collect();
    }
    if let Some(s) = v.as_str() {
        return s.split(|c: char| c.is_whitespace() || c == ',' || c == ';').map(str::trim).filter(|x| !x.is_empty()).map(str::to_string).collect();
    }
    Vec::new()
}
fn validate_header_map(headers: &BTreeMap<String, String>) -> AdminResult<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for (k, v) in headers {
        let name = k.trim();
        if name.is_empty() {
            continue;
        }
        reject_if!(axum::http::header::HeaderName::from_bytes(name.as_bytes()).is_err(), format!("extra_headers.{name} is not a valid HTTP header name"));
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
fn parse_drop_list(codes: Option<&Option<String>>, message: Option<&Option<String>>) -> AdminResult<ParsedDropList> {
    let touched = codes.is_some() || message.is_some();
    let codes_str = codes.and_then(|o| o.as_deref()).unwrap_or("");
    let msg_str = message.and_then(|o| o.as_deref()).unwrap_or("").trim();
    reject_if!(codes_str.len() > 100, "drop_codes is too long");
    reject_if!(msg_str.len() > 200, "drop_message is too long");
    let normalized = validate_status_codes(codes_str, 400, 599).map_err(AdminError::bad)?;
    reject_if!(normalized.is_empty() && !msg_str.is_empty(), "Add a status code to use this drop message.");
    Ok(ParsedDropList { touched, codes: normalized, message: nonempty(msg_str).map(str::to_owned) })
}
async fn apply_drop_list_tx(tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>, provider_id: i64, dl: &ParsedDropList) -> Result<(), sqlx::Error> {
    if !dl.touched {
        return Ok(());
    }
    if dl.codes.is_empty() {
        sqlx::query("DELETE FROM error_rules WHERE provider_id = ? AND origin = 'drop_list'").bind(provider_id).execute(&mut **tx).await?;
        return Ok(());
    }
    let pattern = dl.message.as_deref().map(escape_literal_regex);
    let updated = execute!(&mut **tx, "UPDATE error_rules SET status_codes = ?, body_regex = ?, note = ?, enabled = 1
          WHERE provider_id = ? AND origin = 'drop_list'";
        &dl.codes, &pattern, &dl.message, provider_id
    )
    .await?;
    if updated.rows_affected() == 0 {
        execute!(&mut **tx, "INSERT INTO error_rules (provider_id, priority, status_codes, body_regex, action, cooldown_s, note, enabled, origin)
             VALUES (?, ?, ?, ?, 'INVALID_KEY', NULL, ?, 1, 'drop_list')";
            provider_id, DROP_LIST_PRIORITY, &dl.codes, &pattern, &dl.message
        )
        .await?;
    }
    Ok(())
}

fn key_json(state: &AppState, key: &ProviderKey) -> Value {
    let runtime = state.runtime.key_runtime(key);
    let mut value = json!(key);
    value["in_flight"] = json!(runtime.in_flight.load(std::sync::atomic::Ordering::Relaxed));
    value
}
async fn list_providers(State(state): State<AppState>) -> JsonResult {
    let cfg = state.runtime.config.load_full();
    let now = now_ms();
    let drop_rows = sqlx::query("SELECT provider_id, status_codes, note FROM error_rules WHERE origin = 'drop_list' AND provider_id IS NOT NULL").fetch_all(&state.db).await?;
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
            let keys: Vec<_> = cfg.keys_by_provider.get(&p.id).into_iter().flatten().map(|key| key_json(&state, key)).collect();
            let routes: Vec<String> = cfg.routes.iter().filter(|r| r.provider_ids.contains(&p.id)).map(|r| r.name.clone()).collect();
            let (drop_codes, drop_message) = drop_by_provider.get(&p.id).cloned().unwrap_or_default();
            let circuit = state.runtime.provider_circuit(p.id).snapshot(p.id, now);
            let mut v = json!(p);
            v["keys"] = Value::Array(keys);
            v["routes"] = json!(routes);
            v["drop_codes"] = json!(drop_codes);
            v["drop_message"] = json!(drop_message);
            v["circuit"] = json!(circuit);
            v
        })
        .collect();
    Ok(Json(json!({ "providers": providers })))
}

input! { ProviderUpsertBody {
    name: Option<String>, provider_type: Option<String>, base_url: Option<String>, formats: Option<Vec<WireFormat>>,
    protocol_mode: Option<ProtocolMode>, key_strategy: Option<KeyStrategy>, model_map: Option<BTreeMap<String, String>>,
    model_allowlist: Option<bool>, balance_mode: Option<BalanceMode>, balance_path: Option<Option<String>>,
    balance_field: Option<Option<String>>, balance_divisor: Option<f64>, recheck_mode: Option<RecheckMode>, recheck_hours: Option<f64>,
    test_model: Option<Option<String>>, parse_usage: Option<bool>, supports_streaming: Option<bool>, timeout_ms: Option<i64>,
    stream_idle_timeout_ms: Option<i64>, max_concurrency: Option<i64>, cb_failure_threshold: Option<i64>, cb_cooldown_s: Option<i64>,
    extra_headers: Option<BTreeMap<String, String>>, enabled: Option<bool>, drop_codes: Option<Option<String>>,
    drop_message: Option<Option<String>>, keys: Option<Value>, alias_prefix: Option<String>, add_to_default: Option<bool>,
}}
async fn save_provider(State(state): State<AppState>, path: Option<Path<i64>>, audit: Audit, Json(body): Json<ProviderUpsertBody>) -> AdminResult<impl IntoResponse> {
    let old = match path {
        Some(Path(id)) => Some(get_provider_by_id(&state, id).await?),
        None => None,
    };
    // Submitted values take precedence over the existing row, then creation defaults.
    macro_rules! field {
        ($field:ident, $default:expr) => {
            body.$field.or_else(|| old.as_ref().map(|p| p.$field.clone())).unwrap_or_else(|| $default)
        };
    }
    let name = body
        .name
        .as_deref()
        .and_then(nonempty)
        .filter(|s| s.len() <= 80)
        .or_else(|| old.as_ref().map(|p| p.name.as_str()))
        .ok_or_else(|| AdminError::bad("name is required (max 80 chars)"))?;
    let base_url = match (body.base_url.as_deref(), &old) {
        (None, Some(provider)) => provider.base_url.clone(),
        (raw, _) => {
            let raw = if old.is_some() { raw } else { raw.and_then(nonempty).filter(|s| s.len() <= 300) }.ok_or_else(|| AdminError::bad("base_url is required"))?;
            validate_upstream_url(raw, state.config.allow_private_upstreams).map_err(|e| AdminError::bad(e.to_string()))?
        }
    };
    let formats = field!(formats, WireFormat::ALL.to_vec());
    reject_if!(formats.is_empty(), "formats must not be empty");
    let extra_headers = match body.extra_headers {
        Some(headers) => validate_header_map(&headers)?,
        None => old.as_ref().map(|p| p.extra_headers.clone()).unwrap_or_default(),
    };
    let dl = parse_drop_list(body.drop_codes.as_ref(), body.drop_message.as_ref())?;
    let provider_type = field!(provider_type, "relay".to_string());
    let provider_type = if old.is_some() { provider_type.as_str() } else { provider_type.trim() };
    let optional_text = |value: Option<Option<String>>, stored: Option<&String>| match value {
        Some(value) => value.as_deref().and_then(nonempty).map(str::to_owned),
        None => stored.cloned(),
    };
    let balance_path = optional_text(body.balance_path, old.as_ref().and_then(|p| p.balance_path.as_ref()));
    let balance_field = optional_text(body.balance_field, old.as_ref().and_then(|p| p.balance_field.as_ref()));
    let test_model = optional_text(body.test_model, old.as_ref().and_then(|p| p.test_model.as_ref()));
    let sql = match path {
        Some(_) => {
            "UPDATE providers SET
            name = ?, provider_type = ?, base_url = ?, formats = ?, protocol_mode = ?,
            key_strategy = ?, model_map = ?, model_allowlist = ?, balance_mode = ?,
            balance_path = ?, balance_field = ?, balance_divisor = ?, recheck_mode = ?,
            recheck_hours = ?, test_model = ?, parse_usage = ?, supports_streaming = ?,
            timeout_ms = ?, stream_idle_timeout_ms = ?, max_concurrency = ?,
            cb_failure_threshold = ?, cb_cooldown_s = ?, extra_headers = ?, enabled = ?
          WHERE id = ?"
        }
        None => {
            "INSERT INTO providers (
            name, provider_type, base_url, formats, protocol_mode, key_strategy,
            model_map, model_allowlist, balance_mode, balance_path, balance_field,
            balance_divisor, recheck_mode, recheck_hours, test_model, parse_usage,
            supports_streaming, timeout_ms, stream_idle_timeout_ms, max_concurrency,
            cb_failure_threshold, cb_cooldown_s, extra_headers, enabled
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
        }
    };
    let query = bound_query!(sql;
        name, provider_type, &base_url, serde_json::to_string(&formats).unwrap(),
        field!(protocol_mode, ProtocolMode::Passthrough).as_str(), field!(key_strategy, KeyStrategy::Sequential).as_str(),
        serde_json::to_string(&field!(model_map, BTreeMap::new())).unwrap(), field!(model_allowlist, false),
        field!(balance_mode, BalanceMode::Standard).as_str(), balance_path, balance_field,
        field!(balance_divisor, 1.0).clamp(1e-9, 1e12), field!(recheck_mode, RecheckMode::Auto).as_str(),
        field!(recheck_hours, 6.0).clamp(0.25, 720.0), test_model, field!(parse_usage, true),
        field!(supports_streaming, true), field!(timeout_ms, 60_000).clamp(1_000, 300_000),
        field!(stream_idle_timeout_ms, 90_000).clamp(5_000, 600_000), field!(max_concurrency, 0).clamp(0, 10_000),
        field!(cb_failure_threshold, 0).clamp(0, 100), field!(cb_cooldown_s, 60).clamp(5, 3600),
        serde_json::to_string(&extra_headers).unwrap(), field!(enabled, true),
    );
    let mut tx = state.db.begin().await?;
    if let Some(Path(id)) = path {
        query.bind(id).execute(&mut *tx).await?;
        apply_drop_list_tx(&mut tx, id, &dl).await?;
        commit_config(&state, tx).await?;
        audit.log("provider.update", "provider", Some(id), &format!("updated provider '{name}'")).await;
        return Ok((StatusCode::OK, ok()));
    }
    let provider_id = query.execute(&mut *tx).await?.last_insert_rowid();
    let keys = AddKeysBody { keys: body.keys.unwrap_or_default(), alias_prefix: body.alias_prefix, weight: None, max_concurrency: None };
    let (fresh_keys, dupes) = keys.unique_keys();
    keys.insert(&state, &mut tx, provider_id, &fresh_keys, 0).await?;
    if body.add_to_default.unwrap_or(true) {
        if let Some(def_route_id) = sqlx::query_scalar::<_, i64>("SELECT id FROM routes WHERE is_default = 1 LIMIT 1").fetch_optional(&mut *tx).await? {
            execute!(&mut *tx, "INSERT OR IGNORE INTO route_providers (route_id, provider_id, position)
                 VALUES (?, ?, (SELECT COALESCE(MAX(position), -1) + 1 FROM route_providers WHERE route_id = ?))";
                def_route_id, provider_id, def_route_id
            )
            .await?;
        }
    }
    apply_drop_list_tx(&mut tx, provider_id, &dl).await?;
    commit_config(&state, tx).await?;
    audit.log("provider.create", "provider", Some(provider_id), &format!("created provider '{name}' with {} keys", fresh_keys.len())).await;
    let (fetched_models, models_error) = discover_models(&state, provider_id, &base_url, &extra_headers, fresh_keys.first()).await;
    Ok((
        StatusCode::CREATED,
        Json(json!({"id": provider_id, "keys": { "added": fresh_keys.len(), "duplicates": dupes }, "models": fetched_models,
            "models_error": models_error})),
    ))
}

async fn discover_models(state: &AppState, id: i64, url: &str, headers: &BTreeMap<String, String>, key: Option<&String>) -> (Option<Vec<String>>, Option<String>) {
    let Some(key) = key else { return (None, None) };
    match state.upstream.fetch_models(url, headers, key, false).await {
        Ok(models) => {
            let _ = execute!(&state.db, "UPDATE providers SET models = ?, models_fetched_at = ? WHERE id = ?";
                serde_json::to_string(&models).unwrap(), now_ms(), id
            )
            .await;
            let _ = state.reload_config().await;
            (Some(models), None)
        }
        Err(e) => (None, Some(redact_secret(&e.to_string(), key))),
    }
}

async fn delete_provider(State(state): State<AppState>, Path(id): Path<i64>, audit: Audit) -> JsonResult {
    delete_config(
        &state,
        id,
        &[
            "DELETE FROM provider_keys WHERE provider_id = ?",
            "DELETE FROM route_providers WHERE provider_id = ?",
            "DELETE FROM error_rules WHERE provider_id = ?",
            "DELETE FROM providers WHERE id = ?",
        ],
    )
    .await?;
    audit.log("provider.delete", "provider", Some(id), &format!("deleted provider id={id}")).await;
    Ok(ok())
}
input! { TestConnectionBody {
    base_url: String, extra_headers: Option<BTreeMap<String, String>>, keys: Option<Value>, provider_id: Option<i64>,
}}
async fn first_provider_key(state: &AppState, id: i64, missing: &str) -> AdminResult<Zeroizing<String>> {
    let enc: String = sqlx::query_scalar("SELECT key_enc FROM provider_keys WHERE provider_id = ? ORDER BY (status = 'active') DESC, priority LIMIT 1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AdminError::bad(missing))?;
    Ok(decrypt_secret(&enc, state.config.encryption_key.as_str())?)
}
async fn test_connection(State(state): State<AppState>, Json(body): Json<TestConnectionBody>) -> JsonResult {
    let base_url = validate_upstream_url(&body.base_url, state.config.allow_private_upstreams).map_err(|e| AdminError::bad(e.to_string()))?;
    let extra = validate_header_map(&body.extra_headers.unwrap_or_default())?;
    let api_key = match (split_raw_keys(body.keys.as_ref()).into_iter().next(), body.provider_id) {
        (Some(key), _) => Zeroizing::new(key),
        (None, Some(id)) => first_provider_key(&state, id, "no key to test with").await?,
        _ => return Err(AdminError::bad("no key to test with")),
    };
    let t0 = std::time::Instant::now();
    match state.upstream.fetch_models(&base_url, &extra, &api_key, true).await {
        Ok(models) => Ok(Json(json!({"ok": true, "count": models.len(), "ms": t0.elapsed().as_millis() as u64}))),
        Err(e) => {
            let raw = redact_secret(&e.to_string(), &api_key);
            let msg: String = raw.chars().take(300).collect();
            let ms = t0.elapsed().as_millis() as u64;
            if msg.starts_with("not JSON:") {
                return Ok(Json(json!({"ok": false, "status": 200,
                    "message": format!("{NOT_A_MODEL_LIST}. The base URL may point at a web page"), "ms": ms})));
            }
            let (status, message) = msg
                .strip_prefix("HTTP ")
                .and_then(|rest| rest.split_once(": "))
                .and_then(|(code, detail)| Some((code.parse::<u16>().ok()?, detail)))
                .unwrap_or((0, msg.as_str()));
            Ok(Json(json!({"ok": false, "status": status, "message": message, "ms": ms})))
        }
    }
}

async fn fetch_provider_models(State(state): State<AppState>, Path(id): Path<i64>) -> JsonResult {
    let provider = get_provider_by_id(&state, id).await?;
    let plain = first_provider_key(&state, id, "add at least one API key before fetching models").await?;
    let models = state
        .upstream
        .fetch_models(&provider.base_url, &provider.extra_headers, plain.as_str(), false)
        .await
        .map_err(|e| AdminError { status: StatusCode::BAD_GATEWAY, message: format!("could not fetch models: {}", redact_secret(&e.to_string(), plain.as_str())) })?;
    let mut tx = state.db.begin().await?;
    execute!(&mut *tx, "UPDATE providers SET models = ?, models_fetched_at = ? WHERE id = ?";
        serde_json::to_string(&models).unwrap(), now_ms(), id
    )
    .await?;
    commit_config(&state, tx).await?;
    Ok(Json(json!({ "models": models })))
}
input! { AddKeysBody { keys: Value, alias_prefix: Option<String>, weight: Option<i64>, max_concurrency: Option<i64> } }
impl AddKeysBody {
    fn unique_keys(&self) -> (Vec<String>, usize) {
        let mut seen = HashSet::new();
        let mut keys = split_raw_keys(Some(&self.keys));
        let count = keys.len();
        keys.retain(|key| seen.insert(key.clone()));
        let duplicates = count - keys.len();
        (keys, duplicates)
    }
    async fn insert(&self, state: &AppState, tx: &mut sqlx::SqliteConnection, id: i64, keys: &[String], start: i64) -> AdminResult<()> {
        let prefix = self.alias_prefix.as_deref().and_then(nonempty).map(|s| s.chars().take(40).collect::<String>());
        for (idx, key) in keys.iter().enumerate() {
            let priority = start + idx as i64;
            let alias = prefix.as_ref().map(|p| format!("{p} {}", priority + 1)).unwrap_or_default();
            let enc = encrypt_secret(key, state.config.encryption_key.as_str())?;
            execute!(&mut *tx, "INSERT INTO provider_keys (provider_id, alias, key_enc, key_hint, priority, weight, max_concurrency)
                 VALUES (?, ?, ?, ?, ?, ?, ?)";
                id, alias, enc, key_hint(key), priority, self.weight.unwrap_or(1).clamp(1, 1000),
                self.max_concurrency.map(|v| v.clamp(0, 10_000))
            )
            .await?;
        }
        Ok(())
    }
}

async fn add_provider_keys(State(state): State<AppState>, Path(id): Path<i64>, audit: Audit, Json(body): Json<AddKeysBody>) -> JsonResult {
    let provider = get_provider_by_id(&state, id).await?;
    let (mut fresh, mut dupes) = body.unique_keys();
    reject_if!(fresh.is_empty(), "no keys provided");
    let existing_rows = sqlx::query("SELECT key_enc, priority FROM provider_keys WHERE provider_id = ?").bind(id).fetch_all(&state.db).await?;
    let mut existing = HashSet::new();
    let mut max_prio: i64 = -1;
    for r in existing_rows {
        max_prio = max_prio.max(r.get("priority"));
        let enc: String = r.get("key_enc");
        if let Ok(plain) = decrypt_secret(&enc, state.config.encryption_key.as_str()) {
            existing.insert(plain.as_str().to_string());
        }
    }
    let count = fresh.len();
    fresh.retain(|key| !existing.contains(key));
    dupes += count - fresh.len();
    if !fresh.is_empty() {
        let mut tx = state.db.begin().await?;
        body.insert(&state, &mut tx, id, &fresh, max_prio + 1).await?;
        commit_config(&state, tx).await?;
        audit.log("key.add", "provider", Some(id), &format!("added {} keys to provider '{}'", fresh.len(), provider.name)).await;
    }
    let models = if provider.models.is_empty() { discover_models(&state, id, &provider.base_url, &provider.extra_headers, fresh.first()).await.0 } else { None };
    Ok(Json(json!({"added": fresh.len(), "duplicates": dupes, "models": models})))
}
input! { ReorderKeysBody { ids: Vec<i64> } }
async fn reorder_provider_keys(State(state): State<AppState>, Path(id): Path<i64>, Json(body): Json<ReorderKeysBody>) -> JsonResult {
    let mut tx = state.db.begin().await?;
    for (idx, kid) in body.ids.iter().enumerate() {
        execute!(&mut *tx, "UPDATE provider_keys SET priority = ? WHERE id = ? AND provider_id = ?"; idx as i64, kid, id).await?;
    }
    commit_config(&state, tx).await?;
    Ok(ok())
}
async fn check_balance(state: &AppState, provider: &Provider, key: &ProviderKey, best_effort: bool) -> AdminResult<BalanceResult> {
    if key.status == KeyStatus::Invalid {
        return Ok(BalanceResult { supported: false, balance: None, error: Some("Key is dropped.".into()) });
    }
    let result = state.upstream.check_balance(provider, key, state.config.encryption_key.as_str()).await;
    let write = execute!(&state.db, "UPDATE provider_keys SET balance = COALESCE(?, balance), balance_checked_at = ? WHERE id = ? AND status != 'invalid'";
        result.balance, now_ms(), key.id
    )
    .await;
    if !best_effort {
        write?;
    }
    Ok(result)
}

async fn check_provider_balances(State(state): State<AppState>, Path(id): Path<i64>) -> JsonResult {
    let provider = get_provider_by_id(&state, id).await?;
    let rows = sqlx::query("SELECT * FROM provider_keys WHERE provider_id = ? ORDER BY priority LIMIT 25").bind(id).fetch_all(&state.db).await?;
    let mut results = Vec::with_capacity(rows.len());
    for row in rows {
        let key = parse_key_row(&row);
        let r = check_balance(&state, &provider, &key, true).await?;
        results.push(json!({"key_id": key.id, "supported": r.supported, "balance": r.balance, "error": r.error}));
    }
    let _ = state.reload_config().await;
    Ok(Json(json!({ "results": results })))
}
async fn health_check_provider(State(state): State<AppState>, Path(id): Path<i64>) -> AdminResult<impl IntoResponse> {
    let provider = get_provider_by_id(&state, id).await?;
    let plain = first_provider_key(&state, id, "provider has no API keys").await?;
    let probe = state.upstream.health_probe(&provider, plain.as_str()).await;
    let status_str = if probe.healthy { "healthy" } else { "unhealthy" };
    let err_opt = (!probe.healthy).then_some(&probe.detail);
    execute!(&state.db, "UPDATE providers SET health_status = ?, last_health_check_at = ?, last_health_error = ? WHERE id = ?";
        status_str, now_ms(), err_opt, id
    )
    .await?;
    if probe.healthy {
        state.runtime.provider_circuit(id).record_success(probe.ms as f64);
    }
    let _ = state.reload_config().await;
    Ok(Json(probe))
}

async fn reset_provider_circuit(State(state): State<AppState>, Path(id): Path<i64>, audit: Audit) -> JsonResult {
    let _ = get_provider_by_id(&state, id).await?;
    state.runtime.provider_circuit(id).reset();
    audit.log("provider.circuit_reset", "provider", Some(id), &format!("reset circuit breaker for provider id={id}")).await;
    Ok(ok())
}
async fn list_all_keys(State(state): State<AppState>) -> JsonResult {
    let cfg = state.runtime.config.load_full();
    let mut keys_out = Vec::new();
    let mut providers: Vec<_> = cfg.providers.values().collect();
    providers.sort_by_key(|p| p.id);
    for p in providers {
        for key in cfg.keys_by_provider.get(&p.id).into_iter().flatten() {
            let mut v = key_json(&state, key);
            v["provider_name"] = json!(p.name);
            keys_out.push(v);
        }
    }
    Ok(Json(json!({ "keys": keys_out })))
}
input! { UpdateKeyBody {
    alias: Option<String>, status: Option<String>, weight: Option<i64>, max_concurrency: Option<Option<i64>>, priority: Option<i64>,
}}
async fn update_key(State(state): State<AppState>, Path(id): Path<i64>, audit: Audit, Json(body): Json<UpdateKeyBody>) -> JsonResult {
    let (key, _provider) = get_key_with_provider(&state, id).await?;
    if body.alias.is_some() || body.weight.is_some() || body.max_concurrency.is_some() || body.priority.is_some() {
        let alias = body.alias.map(|s| s.trim().chars().take(60).collect::<String>()).unwrap_or(key.alias.clone());
        let weight = body.weight.unwrap_or(key.weight).clamp(1, 1000);
        let max_conc = match body.max_concurrency {
            Some(v) => v.map(|n| n.clamp(0, 10_000)),
            None => key.max_concurrency,
        };
        let priority = body.priority.unwrap_or(key.priority);
        let mut tx = state.db.begin().await?;
        execute!(&mut *tx, "UPDATE provider_keys SET alias = ?, weight = ?, max_concurrency = ?, priority = ? WHERE id = ?";
            &alias, weight, max_conc, priority, id
        )
        .await?;
        bump_config_version(&mut tx).await?;
        tx.commit().await?;
    }
    if let Some(status) = body.status.as_deref() {
        let patch = match status {
            "active" => KeyStatePatch::active(),
            "disabled" => KeyStatePatch { status: KeyStatus::Disabled, status_reason: Some("disabled manually".into()), ..KeyStatePatch::active() },
            _ => return Err(AdminError::bad(r#"status must be "active" or "disabled""#)),
        };
        // Only explicit re-enabling can override protected key states.
        state.apply_key_patch(&key, patch, status == "active").await?;
    }
    state.reload_config().await?;
    audit.log("key.update", "provider_key", Some(id), &format!("updated key id={id}")).await;
    Ok(ok())
}

async fn delete_key(State(state): State<AppState>, Path(id): Path<i64>, audit: Audit) -> JsonResult {
    delete_config(&state, id, &["DELETE FROM provider_keys WHERE id = ?"]).await?;
    audit.log("key.delete", "provider_key", Some(id), &format!("deleted key id={id}")).await;
    Ok(ok())
}
async fn check_single_balance(State(state): State<AppState>, Path(id): Path<i64>) -> JsonResult {
    let (key, provider) = get_key_with_provider(&state, id).await?;
    let result = check_balance(&state, &provider, &key, false).await?;
    if key.status != KeyStatus::Invalid {
        let _ = state.reload_config().await;
    }
    Ok(Json(json!(result)))
}
async fn test_single_key(State(state): State<AppState>, Path(id): Path<i64>) -> JsonResult {
    let (key, provider) = get_key_with_provider(&state, id).await?;
    let status_before = key.status;
    let cfg = state.runtime.config.load_full();
    let r = state.upstream.test_key(&provider, &key, &cfg.rules, state.config.encryption_key.as_str()).await;
    if !status_before.is_protected() {
        if r.ok && status_before != KeyStatus::Active {
            let _ = state.apply_key_patch(&key, KeyStatePatch::active(), false).await;
        } else if !r.ok {
            if let Some(ref cls) = r.cls {
                if let Some(patch) = patch_for_action(&provider, cls.action, &cls.reason, cls.cooldown_s, r.status, now_ms()) {
                    let _ = state.apply_key_patch(&key, patch, false).await;
                }
            }
        }
    }
    let mut v = json!(r);
    v["key_status"] = json!(status_before);
    Ok(Json(v))
}

async fn recheck_single_key(State(state): State<AppState>, Path(id): Path<i64>) -> AdminResult<impl IntoResponse> {
    let (key, provider) = get_key_with_provider(&state, id).await?;
    let outcome = recheck_key(&state, &provider, &key).await;
    Ok(Json(outcome))
}
