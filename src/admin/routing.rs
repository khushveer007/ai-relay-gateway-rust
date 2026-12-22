use super::{commit_config, delete_config, nonempty, ok, AdminError, AdminResult, Audit, JsonResult};
use crate::crypto::{generate_gateway_key, sha256_hex};
use crate::db::models::{gateway_key_disabled_reason, ErrorAction, GatewayModelTarget, RuleOrigin};
use crate::db::{bump_config_version, parse_gateway_key_row, parse_rule_row};
use crate::domain::error_rules::{classify, compile_rule_regex, validate_status_codes};
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use sqlx::Row;
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/routes", get(list_routes).post(save_route))
        .route("/routes/{id}", put(save_route).delete(delete_route))
        .route("/rules", get(list_rules).post(save_rule))
        .route("/rules/{id}", put(save_rule).delete(delete_rule))
        .route("/rules/test", post(test_rules))
        .route("/gateway-keys", get(list_gateway_keys).post(create_gateway_key))
        .route("/gateway-keys/{id}", put(update_gateway_key).delete(delete_gateway_key))
}
// ---------------- Routes ----------------
async fn list_routes(State(state): State<AppState>) -> JsonResult {
    let cfg = state.runtime.config.load_full();
    Ok(Json(json!({ "routes": cfg.routes })))
}
input! { RouteInput {
    name: String, #[serde(default)] model_patterns: Vec<String>, #[serde(default)] provider_ids: Vec<i64>, #[serde(default)] position: i64,
}}
async fn save_route(State(state): State<AppState>, path: Option<Path<i64>>, audit: Audit, Json(body): Json<RouteInput>) -> AdminResult<impl IntoResponse> {
    let name = body.name.trim();
    reject_if!(name.is_empty() || name.len() > 60, "route name is required (max 60 chars)");
    let patterns: Vec<_> = body.model_patterns.iter().filter_map(|s| nonempty(s)).collect();
    let sql = match path {
        Some(_) => "UPDATE routes SET name = ?, model_patterns = ?, position = ? WHERE id = ?",
        None => "INSERT INTO routes (name, model_patterns, position) VALUES (?, ?, ?)",
    };
    let query = sqlx::query(sql).bind(name).bind(serde_json::to_string(&patterns).unwrap()).bind(body.position.clamp(0, 100_000));
    let mut tx = state.db.begin().await?;
    let id = if let Some(Path(id)) = path {
        if query.bind(id).execute(&mut *tx).await?.rows_affected() == 0 {
            return Err(AdminError::not_found("route not found"));
        }
        sqlx::query("DELETE FROM route_providers WHERE route_id = ?").bind(id).execute(&mut *tx).await?;
        id
    } else {
        query.execute(&mut *tx).await?.last_insert_rowid()
    };
    let mut seen = std::collections::HashSet::new();
    let pids = body.provider_ids.into_iter().filter(|&pid| pid > 0 && seen.insert(pid));
    for (idx, pid) in pids.enumerate() {
        execute!(&mut *tx, "INSERT INTO route_providers (route_id, provider_id, position) VALUES (?, ?, ?)";
            id, pid, idx as i64
        )
        .await?;
    }
    commit_config(&state, tx).await?;
    if path.is_some() {
        audit.log("route.update", "route", Some(id), &format!("updated route '{name}'")).await;
        Ok((StatusCode::OK, ok()))
    } else {
        audit.log("route.create", "route", Some(id), &format!("created route '{name}'")).await;
        Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
    }
}

async fn delete_route(State(state): State<AppState>, Path(id): Path<i64>, audit: Audit) -> JsonResult {
    let is_default: Option<i64> = sqlx::query_scalar("SELECT is_default FROM routes WHERE id = ?").bind(id).fetch_optional(&state.db).await?;
    match is_default {
        None => return Err(AdminError::not_found("route not found")),
        Some(1) => return Err(AdminError::bad("the default route cannot be deleted")),
        _ => {}
    }
    delete_config(
        &state,
        id,
        &["UPDATE gateway_keys SET route_id = NULL WHERE route_id = ?", "DELETE FROM route_providers WHERE route_id = ?", "DELETE FROM routes WHERE id = ?"],
    )
    .await?;
    audit.log("route.delete", "route", Some(id), &format!("deleted route id={id}")).await;
    Ok(ok())
}
// ---------------- Error Rules ----------------
async fn list_rules(State(state): State<AppState>) -> JsonResult {
    let rows = sqlx::query("SELECT * FROM error_rules ORDER BY (provider_id IS NULL), provider_id, priority, id").fetch_all(&state.db).await?;
    let rules: Vec<_> = rows.iter().map(parse_rule_row).collect();
    Ok(Json(json!({"rules": rules, "actions": ErrorAction::ALL})))
}
input! { RuleInput {
    provider_id: Option<i64>, priority: Option<i64>, status_codes: Option<String>, body_regex: Option<String>, action: ErrorAction,
    #[allow(dead_code)] cooldown_s: Option<i64>, note: Option<String>, enabled: Option<bool>,
}}
async fn save_rule(State(state): State<AppState>, path: Option<Path<i64>>, audit: Audit, Json(body): Json<RuleInput>) -> AdminResult<impl IntoResponse> {
    if let Some(Path(id)) = path {
        refuse_drop_list_rule(&state, id).await?;
    }
    let status_codes = validate_status_codes(body.status_codes.as_deref().unwrap_or(""), 100, 999)
        .map_err(|_| AdminError::bad("status_codes must look like \"402\" or \"401,403\" or \"500-599\""))?;
    let body_regex = body.body_regex.as_deref().and_then(nonempty);
    if let Some(re_str) = body_regex {
        reject_if!(re_str.len() > 2000, "body_regex is too long");
        compile_rule_regex(re_str).map_err(|e| AdminError::bad(format!("invalid regex: {e}")))?;
    }
    reject_if!(status_codes.is_empty() && body_regex.is_none(), "a rule needs a status code filter, a body regex, or both");
    let note = body.note.as_deref().and_then(nonempty).map(|s| s.chars().take(200).collect::<String>());
    let sql = match path {
        Some(_) => {
            "UPDATE error_rules
            SET provider_id = ?, priority = ?, status_codes = ?, body_regex = ?,
                action = ?, cooldown_s = NULL, note = ?, enabled = ?
          WHERE id = ?"
        }
        None => {
            "INSERT INTO error_rules (provider_id, priority, status_codes, body_regex, action, cooldown_s, note, enabled, origin)
         VALUES (?, ?, ?, ?, ?, NULL, ?, ?, 'rule')"
        }
    };
    let mut tx = state.db.begin().await?;
    let action = body.action.as_str();
    let query = bound_query!(sql;
        body.provider_id.filter(|&id| id > 0), body.priority.unwrap_or(100).clamp(0, 100_000), status_codes, body_regex,
        action, note, body.enabled.unwrap_or(true),
    );
    if let Some(Path(id)) = path {
        query.bind(id).execute(&mut *tx).await?;
        commit_config(&state, tx).await?;
        audit.log("rule.update", "error_rule", Some(id), &format!("updated error rule id={id}")).await;
        Ok((StatusCode::OK, ok()))
    } else {
        let id = query.execute(&mut *tx).await?.last_insert_rowid();
        commit_config(&state, tx).await?;
        audit.log("rule.create", "error_rule", Some(id), &format!("created error rule action={action}")).await;
        Ok((StatusCode::CREATED, Json(json!({ "ok": true, "id": id }))))
    }
}

async fn refuse_drop_list_rule(state: &AppState, id: i64) -> AdminResult<()> {
    let origin: Option<String> = sqlx::query_scalar("SELECT origin FROM error_rules WHERE id = ?").bind(id).fetch_optional(&state.db).await?;
    if origin.as_deref() == Some(RuleOrigin::DropList.as_str()) {
        return Err(AdminError::conflict("This rule comes from a provider's drop list. Edit it in the provider."));
    }
    Ok(())
}
async fn delete_rule(State(state): State<AppState>, Path(id): Path<i64>, audit: Audit) -> JsonResult {
    refuse_drop_list_rule(&state, id).await?;
    delete_config(&state, id, &["DELETE FROM error_rules WHERE id = ?"]).await?;
    audit.log("rule.delete", "error_rule", Some(id), &format!("deleted error rule id={id}")).await;
    Ok(ok())
}
input! { TestRuleBody { provider_id: Option<i64>, status: Option<u16>, body: Option<String>, retry_after: Option<String> } }
async fn test_rules(State(state): State<AppState>, Json(body): Json<TestRuleBody>) -> AdminResult<impl IntoResponse> {
    let cfg = state.runtime.config.load_full();
    let res = classify(&cfg.rules, body.provider_id.unwrap_or(0), body.status.unwrap_or(200), body.body.as_deref().unwrap_or(""), body.retry_after.as_deref());
    Ok(Json(res))
}
// ---------------- Gateway Keys ----------------
type GatewayModelMap = std::collections::BTreeMap<String, GatewayModelTarget>;
async fn list_gateway_keys(State(state): State<AppState>) -> JsonResult {
    let rows = sqlx::query("SELECT * FROM gateway_keys ORDER BY id").fetch_all(&state.db).await?;
    let mut keys: Vec<_> = rows.iter().map(parse_gateway_key_row).collect();
    for key in &mut keys {
        if key.spend_limit_nano_usd.is_some() && state.runtime.pending_unknown_costs.contains_key(&key.id) && key.disabled_reason.as_deref() != Some("manual") {
            key.enabled = false;
            key.disabled_reason = Some("unknown_cost".into());
        }
    }
    Ok(Json(json!({ "keys": keys })))
}
input! { CreateGatewayKeyBody {
    name: String, route_id: Option<i64>, model_map: Option<GatewayModelMap>, rpm_limit: Option<i64>, max_concurrency: Option<i64>,
    spend_limit_usd: Option<String>,
}}
async fn create_gateway_key(State(state): State<AppState>, audit: Audit, Json(body): Json<CreateGatewayKeyBody>) -> AdminResult<impl IntoResponse> {
    let name = body.name.trim().to_string();
    reject_if!(name.is_empty() || name.len() > 60, "name is required (max 60 chars)");
    let key = generate_gateway_key();
    let key_hash = sha256_hex(&key);
    let key_prefix: String = key.chars().take(12).collect();
    let route_id = body.route_id.filter(|&id| id > 0);
    let model_map = validate_gateway_model_map(body.model_map.unwrap_or_default())?;
    validate_gateway_model_providers(&state.db, &model_map).await?;
    let rpm_limit = body.rpm_limit.filter(|&v| v > 0);
    let max_concurrency = body.max_concurrency.filter(|&v| v > 0);
    let spend_limit_nano_usd = parse_spend_limit_usd(body.spend_limit_usd.as_deref())?;
    let disabled_reason = gateway_key_disabled_reason(false, false, spend_limit_nano_usd, 0);
    let mut tx = state.db.begin().await?;
    let res = execute!(&mut *tx, "INSERT INTO gateway_keys (
            name, key_hash, key_prefix, route_id, model_map, rpm_limit, max_concurrency,
            spend_limit_nano_usd, enabled, disabled_reason
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)";
        &name, &key_hash, &key_prefix, route_id, serde_json::to_string(&model_map).unwrap(), rpm_limit, max_concurrency,
        spend_limit_nano_usd, disabled_reason.is_none(), disabled_reason
    )
    .await?;
    let id = res.last_insert_rowid();
    commit_config(&state, tx).await?;
    audit.log("gateway_key.create", "gateway_key", Some(id), &format!("created gateway key '{name}'")).await;
    Ok((StatusCode::CREATED, Json(json!({ "id": id, "key": key }))))
}

input! { UpdateGatewayKeyBody {
    name: String, #[serde(default, deserialize_with = "nullable_update")] route_id: Option<Option<i64>>,
    model_map: Option<GatewayModelMap>, #[serde(default, deserialize_with = "nullable_update")] rpm_limit: Option<Option<i64>>,
    #[serde(default, deserialize_with = "nullable_update")] max_concurrency: Option<Option<i64>>, enabled: Option<bool>,
    #[serde(default, deserialize_with = "nullable_update")] spend_limit_usd: Option<Option<String>>,
}}
// Missing fields preserve the stored value. An explicit JSON null clears it.
fn nullable_update<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(deserializer).map(Some)
}
async fn update_gateway_key(State(state): State<AppState>, Path(id): Path<i64>, audit: Audit, Json(body): Json<UpdateGatewayKeyBody>) -> JsonResult {
    let name = body.name.trim().to_string();
    reject_if!(name.is_empty() || name.len() > 60, "name is required (max 60 chars)");
    let model_map = body.model_map.map(validate_gateway_model_map).transpose()?;
    if let Some(model_map) = &model_map {
        validate_gateway_model_providers(&state.db, model_map).await?;
    }
    let spend_limit_update = body.spend_limit_usd.map(|amount| parse_spend_limit_usd(amount.as_deref())).transpose()?;
    // Once a write starts, keep commit and publication together even if the admin closes the connection while SQLite is working.
    let update_task = tokio::spawn(async move {
        let state_guard = state.gateway_key_state_lock.lock().await;
        let pending = state.runtime.pending_unknown_costs.get(&id).map(|v| v.clone());
        let mut tx = state.db.begin_with("BEGIN IMMEDIATE").await?;
        let existing = sqlx::query(
            "SELECT enabled, spend_limit_nano_usd, spend_total_nano_usd, disabled_reason,
                    route_id, rpm_limit, max_concurrency
             FROM gateway_keys WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| AdminError::not_found("gateway key not found"))?;
        let positive = |field: Option<Option<i64>>, name: &str| field.unwrap_or_else(|| existing.get(name)).filter(|&v| v > 0);
        let route_id = positive(body.route_id, "route_id");
        let rpm_limit = positive(body.rpm_limit, "rpm_limit");
        let max_concurrency = positive(body.max_concurrency, "max_concurrency");
        let spend_limit_nano_usd = spend_limit_update.unwrap_or_else(|| existing.get("spend_limit_nano_usd"));
        let previous: Option<String> = existing.get("disabled_reason");
        let manual = previous.as_deref() == Some("manual") || (previous.is_none() && existing.get::<i64, _>("enabled") == 0);
        let disabled_reason = gateway_key_disabled_reason(
            body.enabled.map_or(manual, |enabled| !enabled),
            body.enabled != Some(true) && (previous.as_deref() == Some("unknown_cost") || pending.is_some()),
            spend_limit_nano_usd,
            existing.get("spend_total_nano_usd"),
        );
        execute!(&mut *tx, "UPDATE gateway_keys
             SET name = ?, route_id = ?, model_map = COALESCE(?, model_map),
                 rpm_limit = ?, max_concurrency = ?, spend_limit_nano_usd = ?,
                 enabled = ?, disabled_reason = ?
             WHERE id = ?";
            &name, route_id, model_map.map(|map| serde_json::to_string(&map).unwrap()), rpm_limit, max_concurrency,
            spend_limit_nano_usd, disabled_reason.is_none(), disabled_reason, id
        )
        .await?;
        bump_config_version(&mut tx).await?;
        tx.commit().await?;
        state.reload_config_with_lock_held().await?;
        if let Some(request_id) = pending {
            // The transaction either persisted this pending stop or explicitly acknowledged it. A later cancellation still needs its own write.
            state.runtime.clear_pending_unknown_cost(id, &request_id);
        }
        drop(state_guard);
        audit.log("gateway_key.update", "gateway_key", Some(id), &format!("updated gateway key '{name}'")).await;
        Ok::<(), AdminError>(())
    });
    match update_task.await {
        Ok(result) => result?,
        Err(err) => {
            tracing::error!(error = %err, gateway_key_id = id, "gateway key update task failed");
            return Err(AdminError::internal("gateway key update task failed"));
        }
    }
    Ok(ok())
}

fn parse_spend_limit_usd(raw: Option<&str>) -> AdminResult<Option<i64>> {
    let Some(value) = raw.and_then(nonempty) else { return Ok(None) };
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    reject_if!(
        (whole.is_empty() && fraction.is_empty()) || !whole.bytes().chain(fraction.bytes()).all(|b| b.is_ascii_digit()) || fraction.len() > 9,
        "spend limit must be a non-negative USD amount with at most 9 decimal places"
    );
    // Parse at nanodollar precision without floating point or rounding.
    format!("{whole}{fraction:0<9}").parse::<i64>().map(Some).map_err(|_| AdminError::bad("spend limit is too large"))
}
fn validate_gateway_model_map(model_map: GatewayModelMap) -> AdminResult<GatewayModelMap> {
    let mut validated = std::collections::BTreeMap::new();
    for (pattern, mut target) in model_map {
        let pattern = pattern.trim().to_string();
        let model = target.model.trim().to_string();
        reject_if!(pattern.is_empty() || pattern.len() > 200 || model.is_empty() || model.len() > 200, "model patterns and upstream model names must be 1–200 characters");
        reject_if!(target.provider_id <= 0, "model mapping provider_id must be positive");
        target.model = model;
        reject_if!(validated.insert(pattern, target).is_some(), "model mapping patterns must be unique");
        reject_if!(validated.len() > 128, "a gateway key can have at most 128 model mappings");
    }
    Ok(validated)
}

async fn validate_gateway_model_providers(pool: &sqlx::SqlitePool, model_map: &GatewayModelMap) -> AdminResult<()> {
    let ids: std::collections::HashSet<i64> = sqlx::query_scalar("SELECT id FROM providers").fetch_all(pool).await?.into_iter().collect();
    reject_if!(model_map.values().any(|target| !ids.contains(&target.provider_id)), "model mapping references an unknown provider");
    Ok(())
}
async fn delete_gateway_key(State(state): State<AppState>, Path(id): Path<i64>, audit: Audit) -> JsonResult {
    delete_config(&state, id, &["DELETE FROM gateway_keys WHERE id = ?"]).await?;
    audit.log("gateway_key.delete", "gateway_key", Some(id), &format!("deleted gateway key id={id}")).await;
    Ok(ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::AppConfig, db::init_pool};
    #[tokio::test]
    async fn cap_edit_persists_pending_unknown_spend_until_acknowledged() {
        let dir = tempfile::tempdir().unwrap();
        let config = AppConfig::for_test(dir.path().join("keys.db"), "test-encryption-key", "unused");
        let db = init_pool(&config.database_path, 2).await.unwrap();
        let id = sqlx::query(
            "INSERT INTO gateway_keys (name, key_hash, key_prefix, spend_limit_nano_usd,
                rpm_limit, max_concurrency, enabled, disabled_reason)
             VALUES ('cap', 'hash', 'prefix', 0, 15, 3, 0, 'spend_limit')",
        )
        .execute(&db)
        .await
        .unwrap()
        .last_insert_rowid();
        let (state, _) = AppState::new(config, db).await.unwrap();
        let update =
            |body| update_gateway_key(State(state.clone()), Path(id), Audit { db: state.db.clone(), ip: "local".into() }, Json(serde_json::from_value(body).unwrap()));
        state.runtime.pending_unknown_costs.insert(id, "first".into());
        let _ = update(json!({"name":"cap", "spend_limit_usd":"20"})).await.unwrap();
        let key = state.runtime.config.load().gateway_keys.get("hash").unwrap();
        assert_eq!(key.spend_limit_nano_usd, Some(20_000_000_000));
        assert_eq!(key.rpm_limit, Some(15));
        assert_eq!(key.max_concurrency, Some(3));
        assert!(!key.enabled);
        assert_eq!(key.disabled_reason.as_deref(), Some("unknown_cost"));
        assert!(!state.runtime.pending_unknown_costs.contains_key(&id));
        let reason: String = sqlx::query_scalar("SELECT disabled_reason FROM gateway_keys WHERE id = ?").bind(id).fetch_one(&state.db).await.unwrap();
        assert_eq!(reason, "unknown_cost");
        state.runtime.pending_unknown_costs.insert(id, "second".into());
        state.runtime.clear_pending_unknown_cost(id, "first");
        assert!(state.runtime.pending_unknown_costs.contains_key(&id));
        let _ = update(json!({"name":"cap", "enabled":true})).await.unwrap();
        assert!(!state.runtime.pending_unknown_costs.contains_key(&id));
        assert!(state.runtime.config.load().gateway_keys.get("hash").unwrap().enabled);
        // Clearing the cap removes the spend limit and clears any unknown_cost lock.
        state.runtime.pending_unknown_costs.insert(id, "third".into());
        let _ = update(json!({"name":"cap", "spend_limit_usd":null})).await.unwrap();
        let uncapped = state.runtime.config.load().gateway_keys.get("hash").unwrap();
        assert_eq!(uncapped.spend_limit_nano_usd, None);
        assert!(uncapped.enabled);
        assert_eq!(uncapped.disabled_reason, None);
        assert!(!state.runtime.pending_unknown_costs.contains_key(&id));
    }
}
