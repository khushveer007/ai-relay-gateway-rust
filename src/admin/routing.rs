use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use crate::admin::{extract_client_ip, AdminError, AdminResult};
use crate::crypto::{generate_gateway_key, sha256_hex};
use crate::db::models::{ErrorAction, GatewayModelTarget, RuleOrigin};
use crate::db::{bump_config_version, parse_gateway_key_row, parse_rule_row, record_audit};
use crate::domain::error_rules::{classify, compile_rule_regex, validate_status_codes};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/routes", get(list_routes).post(create_route))
        .route("/routes/{id}", put(update_route).delete(delete_route))
        .route("/rules", get(list_rules).post(create_rule))
        .route("/rules/{id}", put(update_rule).delete(delete_rule))
        .route("/rules/test", post(test_rules))
        .route(
            "/gateway-keys",
            get(list_gateway_keys).post(create_gateway_key),
        )
        .route(
            "/gateway-keys/{id}",
            put(update_gateway_key).delete(delete_gateway_key),
        )
}

// ---------------- Routes ----------------

async fn list_routes(State(state): State<AppState>) -> AdminResult<impl IntoResponse> {
    let cfg = state.runtime.config.load_full();
    Ok(Json(json!({ "routes": cfg.routes })))
}

#[derive(Debug, Deserialize)]
struct RouteInput {
    name: String,
    #[serde(default)]
    model_patterns: Vec<String>,
    #[serde(default)]
    provider_ids: Vec<i64>,
    #[serde(default)]
    position: i64,
}

fn validate_route(body: RouteInput) -> AdminResult<(String, Vec<String>, Vec<i64>, i64)> {
    let name = body.name.trim().to_string();
    if name.is_empty() || name.len() > 60 {
        return Err(AdminError::bad("route name is required (max 60 chars)"));
    }
    let patterns: Vec<String> = body
        .model_patterns
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let mut pids = Vec::new();
    for pid in body.provider_ids {
        if pid > 0 && !pids.contains(&pid) {
            pids.push(pid);
        }
    }
    let pos = body.position.clamp(0, 100_000);
    Ok((name, patterns, pids, pos))
}

async fn create_route(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RouteInput>,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    let (name, patterns, pids, pos) = validate_route(body)?;

    let mut tx = state.db.begin().await?;
    let res = sqlx::query("INSERT INTO routes (name, model_patterns, position) VALUES (?, ?, ?)")
        .bind(&name)
        .bind(serde_json::to_string(&patterns).unwrap())
        .bind(pos)
        .execute(&mut *tx)
        .await?;
    let id = res.last_insert_rowid();

    for (idx, pid) in pids.iter().enumerate() {
        sqlx::query(
            "INSERT INTO route_providers (route_id, provider_id, position) VALUES (?, ?, ?)",
        )
        .bind(id)
        .bind(pid)
        .bind(idx as i64)
        .execute(&mut *tx)
        .await?;
    }
    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    state.reload_config().await?;

    record_audit(
        &state.db,
        Some(&ip),
        "route.create",
        Some("route"),
        Some(&id.to_string()),
        &format!("created route '{name}'"),
        "ok",
    )
    .await;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

async fn update_route(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(body): Json<RouteInput>,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    let (name, patterns, pids, pos) = validate_route(body)?;

    let mut tx = state.db.begin().await?;
    let res =
        sqlx::query("UPDATE routes SET name = ?, model_patterns = ?, position = ? WHERE id = ?")
            .bind(&name)
            .bind(serde_json::to_string(&patterns).unwrap())
            .bind(pos)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    if res.rows_affected() == 0 {
        return Err(AdminError::not_found("route not found"));
    }
    sqlx::query("DELETE FROM route_providers WHERE route_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    for (idx, pid) in pids.iter().enumerate() {
        sqlx::query(
            "INSERT INTO route_providers (route_id, provider_id, position) VALUES (?, ?, ?)",
        )
        .bind(id)
        .bind(pid)
        .bind(idx as i64)
        .execute(&mut *tx)
        .await?;
    }
    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    state.reload_config().await?;

    record_audit(
        &state.db,
        Some(&ip),
        "route.update",
        Some("route"),
        Some(&id.to_string()),
        &format!("updated route '{name}'"),
        "ok",
    )
    .await;
    Ok(Json(json!({ "ok": true })))
}

async fn delete_route(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    let is_default: Option<i64> = sqlx::query_scalar("SELECT is_default FROM routes WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    match is_default {
        None => return Err(AdminError::not_found("route not found")),
        Some(1) => return Err(AdminError::bad("the default route cannot be deleted")),
        _ => {}
    }

    let mut tx = state.db.begin().await?;
    sqlx::query("UPDATE gateway_keys SET route_id = NULL WHERE route_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM route_providers WHERE route_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM routes WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    state.reload_config().await?;

    record_audit(
        &state.db,
        Some(&ip),
        "route.delete",
        Some("route"),
        Some(&id.to_string()),
        &format!("deleted route id={id}"),
        "ok",
    )
    .await;
    Ok(Json(json!({ "ok": true })))
}

// ---------------- Error Rules ----------------

async fn list_rules(State(state): State<AppState>) -> AdminResult<impl IntoResponse> {
    let rows = sqlx::query(
        "SELECT * FROM error_rules ORDER BY (provider_id IS NULL), provider_id, priority, id",
    )
    .fetch_all(&state.db)
    .await?;
    let rules: Vec<_> = rows.iter().map(parse_rule_row).collect();
    Ok(Json(json!({
        "rules": rules,
        "actions": ErrorAction::ALL
    })))
}

#[derive(Debug, Deserialize)]
struct RuleInput {
    provider_id: Option<i64>,
    priority: Option<i64>,
    status_codes: Option<String>,
    body_regex: Option<String>,
    action: ErrorAction,
    #[allow(dead_code)]
    cooldown_s: Option<i64>,
    note: Option<String>,
    enabled: Option<bool>,
}

struct ValidatedRule {
    provider_id: Option<i64>,
    priority: i64,
    status_codes: String,
    body_regex: Option<String>,
    action: ErrorAction,
    cooldown_s: Option<i64>,
    note: Option<String>,
    enabled: bool,
}

fn validate_rule(body: RuleInput) -> AdminResult<ValidatedRule> {
    let status_codes = validate_status_codes(body.status_codes.as_deref().unwrap_or(""), 100, 999)
        .map_err(|_| {
            AdminError::bad("status_codes must look like \"402\" or \"401,403\" or \"500-599\"")
        })?;
    let body_regex = body
        .body_regex
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if let Some(ref re_str) = body_regex {
        if re_str.len() > 2000 {
            return Err(AdminError::bad("body_regex is too long"));
        }
        compile_rule_regex(re_str).map_err(|e| AdminError::bad(format!("invalid regex: {e}")))?;
    }
    if status_codes.is_empty() && body_regex.is_none() {
        return Err(AdminError::bad(
            "a rule needs a status code filter, a body regex, or both",
        ));
    }
    let cooldown_s = None;
    let note = body
        .note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(200).collect::<String>());
    Ok(ValidatedRule {
        provider_id: body.provider_id.filter(|&id| id > 0),
        priority: body.priority.unwrap_or(100).clamp(0, 100_000),
        status_codes,
        body_regex,
        action: body.action,
        cooldown_s,
        note,
        enabled: body.enabled.unwrap_or(true),
    })
}

async fn refuse_drop_list_rule(state: &AppState, id: i64) -> AdminResult<()> {
    let origin: Option<String> = sqlx::query_scalar("SELECT origin FROM error_rules WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    if origin.as_deref() == Some(RuleOrigin::DropList.as_str()) {
        return Err(AdminError::conflict(
            "This rule comes from a provider's drop list. Edit it in the provider.",
        ));
    }
    Ok(())
}

async fn create_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RuleInput>,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    let r = validate_rule(body)?;
    let mut tx = state.db.begin().await?;
    let res = sqlx::query(
        "INSERT INTO error_rules (provider_id, priority, status_codes, body_regex, action, cooldown_s, note, enabled, origin)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'rule')",
    )
    .bind(r.provider_id)
    .bind(r.priority)
    .bind(&r.status_codes)
    .bind(&r.body_regex)
    .bind(r.action.as_str())
    .bind(r.cooldown_s)
    .bind(&r.note)
    .bind(if r.enabled { 1i64 } else { 0i64 })
    .execute(&mut *tx)
    .await?;
    let id = res.last_insert_rowid();
    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    state.reload_config().await?;

    record_audit(
        &state.db,
        Some(&ip),
        "rule.create",
        Some("error_rule"),
        Some(&id.to_string()),
        &format!("created error rule action={}", r.action.as_str()),
        "ok",
    )
    .await;
    Ok((StatusCode::CREATED, Json(json!({ "ok": true, "id": id }))))
}

async fn update_rule(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(body): Json<RuleInput>,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    refuse_drop_list_rule(&state, id).await?;
    let r = validate_rule(body)?;
    let mut tx = state.db.begin().await?;
    sqlx::query(
        "UPDATE error_rules
            SET provider_id = ?, priority = ?, status_codes = ?, body_regex = ?,
                action = ?, cooldown_s = ?, note = ?, enabled = ?
          WHERE id = ?",
    )
    .bind(r.provider_id)
    .bind(r.priority)
    .bind(&r.status_codes)
    .bind(&r.body_regex)
    .bind(r.action.as_str())
    .bind(r.cooldown_s)
    .bind(&r.note)
    .bind(if r.enabled { 1i64 } else { 0i64 })
    .bind(id)
    .execute(&mut *tx)
    .await?;
    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    state.reload_config().await?;

    record_audit(
        &state.db,
        Some(&ip),
        "rule.update",
        Some("error_rule"),
        Some(&id.to_string()),
        &format!("updated error rule id={id}"),
        "ok",
    )
    .await;
    Ok(Json(json!({ "ok": true })))
}

async fn delete_rule(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    refuse_drop_list_rule(&state, id).await?;
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM error_rules WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    state.reload_config().await?;

    record_audit(
        &state.db,
        Some(&ip),
        "rule.delete",
        Some("error_rule"),
        Some(&id.to_string()),
        &format!("deleted error rule id={id}"),
        "ok",
    )
    .await;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Debug, Deserialize)]
struct TestRuleBody {
    provider_id: Option<i64>,
    status: Option<u16>,
    body: Option<String>,
    retry_after: Option<String>,
}

async fn test_rules(
    State(state): State<AppState>,
    Json(body): Json<TestRuleBody>,
) -> AdminResult<impl IntoResponse> {
    let cfg = state.runtime.config.load_full();
    let res = classify(
        &cfg.rules,
        body.provider_id.unwrap_or(0),
        body.status.unwrap_or(200),
        body.body.as_deref().unwrap_or(""),
        body.retry_after.as_deref(),
    );
    Ok(Json(res))
}

// ---------------- Gateway Keys ----------------

async fn list_gateway_keys(State(state): State<AppState>) -> AdminResult<impl IntoResponse> {
    let rows = sqlx::query("SELECT * FROM gateway_keys ORDER BY id")
        .fetch_all(&state.db)
        .await?;
    let keys: Vec<_> = rows.iter().map(parse_gateway_key_row).collect();
    Ok(Json(json!({ "keys": keys })))
}

#[derive(Debug, Deserialize)]
struct CreateGatewayKeyBody {
    name: String,
    route_id: Option<i64>,
    model_map: Option<std::collections::BTreeMap<String, GatewayModelTarget>>,
    rpm_limit: Option<i64>,
    max_concurrency: Option<i64>,
}

async fn create_gateway_key(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateGatewayKeyBody>,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    let name = body.name.trim().to_string();
    if name.is_empty() || name.len() > 60 {
        return Err(AdminError::bad("name is required (max 60 chars)"));
    }
    let key = generate_gateway_key();
    let key_hash = sha256_hex(&key);
    let key_prefix: String = key.chars().take(12).collect();
    let route_id = body.route_id.filter(|&id| id > 0);
    let model_map = validate_gateway_model_map(body.model_map.unwrap_or_default())?;
    validate_gateway_model_providers(&state.db, &model_map).await?;
    let rpm_limit = body.rpm_limit.filter(|&v| v > 0);
    let max_concurrency = body.max_concurrency.filter(|&v| v > 0);

    let mut tx = state.db.begin().await?;
    let res = sqlx::query(
        "INSERT INTO gateway_keys (name, key_hash, key_prefix, route_id, model_map, rpm_limit, max_concurrency)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&name)
    .bind(&key_hash)
    .bind(&key_prefix)
    .bind(route_id)
    .bind(serde_json::to_string(&model_map).unwrap())
    .bind(rpm_limit)
    .bind(max_concurrency)
    .execute(&mut *tx)
    .await?;
    let id = res.last_insert_rowid();
    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    state.reload_config().await?;

    record_audit(
        &state.db,
        Some(&ip),
        "gateway_key.create",
        Some("gateway_key"),
        Some(&id.to_string()),
        &format!("created gateway key '{name}'"),
        "ok",
    )
    .await;
    Ok((StatusCode::CREATED, Json(json!({ "id": id, "key": key }))))
}

#[derive(Debug, Deserialize)]
struct UpdateGatewayKeyBody {
    name: String,
    route_id: Option<i64>,
    model_map: Option<std::collections::BTreeMap<String, GatewayModelTarget>>,
    rpm_limit: Option<i64>,
    max_concurrency: Option<i64>,
    enabled: Option<bool>,
}

async fn update_gateway_key(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(body): Json<UpdateGatewayKeyBody>,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    let name = body.name.trim().to_string();
    if name.is_empty() || name.len() > 60 {
        return Err(AdminError::bad("name is required (max 60 chars)"));
    }
    let route_id = body.route_id.filter(|&r| r > 0);
    let model_map = body.model_map.map(validate_gateway_model_map).transpose()?;
    if let Some(model_map) = &model_map {
        validate_gateway_model_providers(&state.db, model_map).await?;
    }
    let rpm_limit = body.rpm_limit.filter(|&v| v > 0);
    let max_concurrency = body.max_concurrency.filter(|&v| v > 0);
    let enabled = body.enabled.unwrap_or(true);

    let mut tx = state.db.begin().await?;
    sqlx::query(
        "UPDATE gateway_keys SET name = ?, route_id = ?, model_map = COALESCE(?, model_map), rpm_limit = ?, max_concurrency = ?, enabled = ? WHERE id = ?",
    )
    .bind(&name)
    .bind(route_id)
    .bind(model_map.map(|map| serde_json::to_string(&map).unwrap()))
    .bind(rpm_limit)
    .bind(max_concurrency)
    .bind(if enabled { 1i64 } else { 0i64 })
    .bind(id)
    .execute(&mut *tx)
    .await?;
    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    state.reload_config().await?;

    record_audit(
        &state.db,
        Some(&ip),
        "gateway_key.update",
        Some("gateway_key"),
        Some(&id.to_string()),
        &format!("updated gateway key '{name}'"),
        "ok",
    )
    .await;
    Ok(Json(json!({ "ok": true })))
}

fn validate_gateway_model_map(
    model_map: std::collections::BTreeMap<String, GatewayModelTarget>,
) -> AdminResult<std::collections::BTreeMap<String, GatewayModelTarget>> {
    let mut validated = std::collections::BTreeMap::new();
    for (pattern, target) in model_map {
        let pattern = pattern.trim().to_string();
        let model = target.model.trim().to_string();
        if pattern.is_empty() || pattern.len() > 200 || model.is_empty() || model.len() > 200 {
            return Err(AdminError::bad(
                "model patterns and upstream model names must be 1–200 characters",
            ));
        }
        if target.provider_id <= 0 {
            return Err(AdminError::bad(
                "model mapping provider_id must be positive",
            ));
        }
        if validated
            .insert(
                pattern,
                GatewayModelTarget {
                    provider_id: target.provider_id,
                    model,
                },
            )
            .is_some()
        {
            return Err(AdminError::bad("model mapping patterns must be unique"));
        }
        if validated.len() > 128 {
            return Err(AdminError::bad(
                "a gateway key can have at most 128 model mappings",
            ));
        }
    }
    Ok(validated)
}

async fn validate_gateway_model_providers(
    pool: &sqlx::SqlitePool,
    model_map: &std::collections::BTreeMap<String, GatewayModelTarget>,
) -> AdminResult<()> {
    let ids: std::collections::HashSet<i64> = sqlx::query_scalar("SELECT id FROM providers")
        .fetch_all(pool)
        .await?
        .into_iter()
        .collect();
    if model_map
        .values()
        .any(|target| !ids.contains(&target.provider_id))
    {
        return Err(AdminError::bad(
            "model mapping references an unknown provider",
        ));
    }
    Ok(())
}

async fn delete_gateway_key(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM gateway_keys WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    state.reload_config().await?;

    record_audit(
        &state.db,
        Some(&ip),
        "gateway_key.delete",
        Some("gateway_key"),
        Some(&id.to_string()),
        &format!("deleted gateway key id={id}"),
        "ok",
    )
    .await;
    Ok(Json(json!({ "ok": true })))
}
