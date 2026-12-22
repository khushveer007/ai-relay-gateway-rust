use axum::extract::{Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::HeaderValue;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::Stream;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{sqlite::SqliteRow, Column, QueryBuilder, Row, Sqlite};
use std::convert::Infallible;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;

use super::{commit_config, nonempty, ok, AdminError, AdminResult, Audit, JsonResult};
use crate::background::run_full_maintenance;
use crate::db::models::{now_ms, AuditLogRow, KeyStatus, RequestLogRow};
use crate::db::{backup_sqlite_to, export_config_bundle, parse_settings_rows, restore_config_bundle, ConfigBackupBundle};
use crate::state::AppState;
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/settings", get(get_settings).put(update_settings))
        .route("/logs", get(list_logs))
        .route("/stats", get(get_stats))
        .route("/health", get(get_system_health))
        .route("/audit-logs", get(list_audit_logs))
        .route("/backup/sqlite", get(download_sqlite_backup))
        .route("/backup/config", get(download_config_backup))
        .route("/restore/config", post(upload_config_restore))
        .route("/maintenance/run", post(trigger_maintenance))
        .route("/events", get(live_events_sse))
}
async fn get_settings(State(state): State<AppState>) -> AdminResult<impl IntoResponse> {
    let rows = sqlx::query("SELECT key, value FROM settings").fetch_all(&state.db).await?;
    Ok(Json(parse_settings_rows(&rows)))
}
input! { UpdateSettingsBody {
    log_retention_days: Option<i64>, max_attempts: Option<i64>, balance_refresh_hours: Option<f64>, model_refresh_hours: Option<f64>,
    health_check_interval_s: Option<i64>, request_timeout_ms: Option<i64>, stream_idle_timeout_ms: Option<i64>,
    retry_budget_percent: Option<i64>, retry_base_backoff_ms: Option<i64>, keep_retrying_pending_requests: Option<bool>,
}}
async fn update_settings(State(state): State<AppState>, audit: Audit, Json(body): Json<UpdateSettingsBody>) -> JsonResult {
    let config = state.runtime.config.load_full();
    let cur = &config.settings;
    macro_rules! setting {
        ($field:ident $(, $min:literal, $max:literal)?) => {
            (stringify!($field), body.$field.unwrap_or(cur.$field)$(.clamp($min, $max))?.to_string())
        };
    }
    let pairs = [
        setting!(log_retention_days, 1, 365),
        setting!(max_attempts, 1, 40),
        setting!(balance_refresh_hours, 0.5, 168.0),
        setting!(model_refresh_hours, 0.5, 168.0),
        setting!(health_check_interval_s, 30, 86_400),
        setting!(request_timeout_ms, 5_000, 600_000),
        setting!(stream_idle_timeout_ms, 5_000, 600_000),
        setting!(retry_budget_percent, 0, 100),
        setting!(retry_base_backoff_ms, 20, 5_000),
        setting!(keep_retrying_pending_requests),
    ];
    let mut tx = state.db.begin().await?;
    for (k, v) in &pairs {
        execute!(&mut *tx, "INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value";
            k, v
        )
        .await?;
    }
    commit_config(&state, tx).await?;
    audit.log("settings.update", "settings", None, "updated system settings").await;
    Ok(ok())
}
input! { LogsQuery {
    limit: Option<i64>, before: Option<i64>, provider_id: Option<i64>, gateway_key_id: Option<i64>, status: Option<String>,
    model: Option<String>,
}}
async fn list_logs(State(state): State<AppState>, Query(q): Query<LogsQuery>) -> JsonResult {
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let mut qb = QueryBuilder::<Sqlite>::new("SELECT * FROM request_logs WHERE 1");
    if let Some(before) = q.before {
        qb.push(" AND id < ").push_bind(before);
    }
    if let Some(pid) = q.provider_id {
        qb.push(" AND provider_id = ").push_bind(pid);
    }
    if let Some(gkid) = q.gateway_key_id {
        qb.push(" AND gateway_key_id = ").push_bind(gkid);
    }
    qb.push(match q.status.as_deref() {
        Some("ok") => " AND status >= 200 AND status < 300",
        Some("error") => " AND (status < 200 OR status >= 300)",
        Some("failover") => " AND failovers > 0",
        _ => "",
    });
    if let Some(model) = q.model.as_deref().and_then(nonempty) {
        qb.push(" AND instr(lower(model), lower(").push_bind(model).push(")) > 0");
    }
    qb.push(" ORDER BY id DESC LIMIT ").push_bind(limit);
    let rows = qb.build().fetch_all(&state.db).await?;
    let logs: Vec<RequestLogRow> = rows
        .into_iter()
        .map(|r| {
            let attempts_str: Option<String> = r.get("attempts");
            let attempts = attempts_str.as_deref().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default();
            row! { r => RequestLogRow {
                id, ts, request_id, gateway_key_id, route_id, format, path, model, upstream_model, provider_id, key_id,
                status, latency_ms, gateway_overhead_ms, upstream_ttfb_ms, ttfb_ms, input_tokens, output_tokens,
                cache_tokens, cache_write_tokens, cost_nano_usd, cost_reason, priced_model, price_match_type,
                price_tier_threshold_tokens, cache_read_savings_nano_usd, failovers, error,
            } with {
                stream: r.get::<i64, _>("stream") == 1, attempts,
            } }
        })
        .collect();
    let next_before = if logs.len() as i64 == limit { logs.last().map(|l| l.id) } else { None };
    Ok(Json(json!({ "logs": logs, "next_before": next_before })))
}
input! { StatsQuery { range: Option<String> } }
// The stats queries use their SQL aliases as JSON names. All metrics are integers, with null averages preserved when there are no samples.
fn stats_row(row: SqliteRow) -> Value {
    let mut result = serde_json::Map::with_capacity(row.len());
    for (i, column) in row.columns().iter().enumerate() {
        let name = column.name();
        let value = match name {
            "model" => json!(row.get::<String, _>(i)),
            "action" => json!(row.get::<Option<String>, _>(i).unwrap_or_default()),
            "key_id" => json!(row.get::<Option<i64>, _>(i).unwrap_or_default()),
            _ => json!(row.get::<Option<i64>, _>(i)),
        };
        result.insert(name.to_owned(), value);
    }
    Value::Object(result)
}

async fn get_stats(State(state): State<AppState>, Query(q): Query<StatsQuery>) -> JsonResult {
    let (hours, bucket_ms): (i64, i64) = match q.range.as_deref() {
        Some("1h") => (1, 5 * 60_000),
        Some("7d") => (168, 6 * 3_600_000),
        Some("30d") => (720, 24 * 3_600_000),
        _ => (24, 3_600_000),
    };
    let since = now_ms() - hours * 3_600_000;
    const COUNTS: &str = "COUNT(*) AS requests, COALESCE(SUM(input_tokens),0) AS input_tokens, COALESCE(SUM(output_tokens),0) AS output_tokens";
    const OK: &str = "COUNT(*) FILTER(WHERE status >= 200 AND status < 300) AS ok";
    const COST: &str = "COALESCE(SUM(cost_nano_usd),0) AS cost_nano_usd";
    const AVERAGES: &str = "CAST(AVG(latency_ms) AS INTEGER) AS avg_latency, CAST(AVG(ttfb_ms) AS INTEGER) AS avg_ttfb";
    const CACHE: &str = "COALESCE(SUM(cache_tokens),0) AS cache_tokens, COALESCE(SUM(cache_read_savings_nano_usd),0) AS cache_savings_nano_usd";
    let totals_sql = format!(
        "SELECT {COUNTS}, {OK}, {COST}, {CACHE}, {AVERAGES}, COUNT(*) FILTER(WHERE failovers > 0) AS failovered,
            COALESCE(SUM(cache_write_tokens),0) AS cache_write_tokens, CAST(AVG(gateway_overhead_ms) AS INTEGER) AS avg_gateway_overhead
         FROM request_logs WHERE ts >= ?"
    );
    let totals = sqlx::query(&totals_sql).bind(since).map(stats_row).fetch_one(&state.db).await?;
    // The projection and grouping clauses are static. Only the time window is supplied by the request.
    let grouped = async |key: &str, metrics: &str, order: &str| {
        let sql = format!("SELECT {key}, {COUNTS}, {metrics} FROM request_logs WHERE ts >= ? AND {key} IS NOT NULL GROUP BY {key} {order}");
        sqlx::query(&sql).bind(since).map(stats_row).fetch_all(&state.db).await
    };
    let provider_metrics = format!("{OK}, {COST}, CAST(AVG(ttfb_ms) AS INTEGER) AS avg_ttfb");
    let by_provider = grouped("provider_id", &provider_metrics, "ORDER BY requests DESC").await?;
    let by_key = grouped("key_id", "MAX(ts) AS last_used", "").await?;
    let by_model = grouped("model", COST, "ORDER BY requests DESC LIMIT 20").await?;
    let series_sql = format!(
        "SELECT CAST(ts / ?1 AS INTEGER) * ?1 AS bucket, {COUNTS}, {COST}, {CACHE}, {AVERAGES},
            COUNT(*) - COUNT(*) FILTER(WHERE status >= 200 AND status < 300) AS errors, COUNT(*) FILTER(WHERE failovers > 0) AS failovers
         FROM request_logs WHERE ts >= ?2 GROUP BY bucket ORDER BY bucket"
    );
    let series = sqlx::query(&series_sql).bind(bucket_ms).bind(since).map(stats_row).fetch_all(&state.db).await?;
    let attempts = async |columns: &str, group: &str| {
        let sql = format!(
            "SELECT {columns} json_extract(a.value, '$.action') AS action, COUNT(*) AS count
            FROM request_logs r, json_each(r.attempts) a WHERE r.ts >= ? AND json_valid(r.attempts) {group}"
        );
        sqlx::query(&sql).bind(since).map(stats_row).fetch_all(&state.db).await
    };
    let actions = attempts("", "GROUP BY action ORDER BY count DESC").await?;
    let key_failures = attempts("json_extract(a.value, '$.key_id') AS key_id,", "AND json_extract(a.value, '$.action') != 'OK' GROUP BY key_id, action").await?;
    Ok(Json(json!({"hours": hours, "bucket_ms": bucket_ms, "since": since, "totals": totals, "by_provider": by_provider,
        "by_key": by_key, "by_model": by_model, "series": series, "actions": actions, "key_failures": key_failures})))
}

async fn get_system_health(State(state): State<AppState>) -> JsonResult {
    let cfg = state.runtime.config.load_full();
    let now = now_ms();
    let mut providers_vec: Vec<_> = cfg.providers.values().collect();
    providers_vec.sort_by_key(|p| p.id);
    let mut provider_health = Vec::with_capacity(providers_vec.len());
    for p in providers_vec {
        let keys = cfg.keys_by_provider.get(&p.id).map(Vec::as_slice).unwrap_or(&[]);
        let mut counts = KeyStatus::ALL.iter().map(|status| (status.as_str(), 0usize)).collect::<std::collections::BTreeMap<_, _>>();
        let mut in_flight = 0u32;
        for key in keys {
            let runtime = state.runtime.key_runtime(key);
            in_flight += runtime.in_flight.load(Ordering::Relaxed);
            *counts.entry(runtime.health().status.as_str()).or_default() += 1;
        }
        counts.insert("total", keys.len());
        counts.insert("in_flight", in_flight as usize);
        let circuit = state.runtime.provider_circuit(p.id).snapshot(p.id, now);
        provider_health.push(json!({"provider_id": p.id, "name": p.name, "base_url": p.base_url, "enabled": p.enabled,
            "cb_failure_threshold": p.cb_failure_threshold, "health_status": p.health_status,
            "last_health_check_at": p.last_health_check_at, "last_health_error": p.last_health_error, "circuit": circuit, "keys": counts}));
    }
    let db_size_bytes = std::fs::metadata(&state.config.database_path).map(|m| m.len()).unwrap_or(0);
    let log_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM request_logs").fetch_one(&state.db).await.unwrap_or(0);
    Ok(Json(json!({"uptime_s": state.runtime.started_at.elapsed().as_secs(), "version": env!("CARGO_PKG_VERSION"),
        "config_version": cfg.version, "total_requests_since_boot": state.runtime.total_requests.load(Ordering::Relaxed),
        "db_size_bytes": db_size_bytes, "request_log_rows": log_count, "providers": provider_health})))
}
input! { AuditQuery { limit: Option<i64> } }
async fn list_audit_logs(State(state): State<AppState>, Query(q): Query<AuditQuery>) -> JsonResult {
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let logs = sqlx::query_as::<_, AuditLogRow>("SELECT * FROM audit_logs ORDER BY id DESC LIMIT ?").bind(limit).fetch_all(&state.db).await?;
    Ok(Json(json!({ "logs": logs })))
}
async fn download_sqlite_backup(State(state): State<AppState>, audit: Audit) -> AdminResult<Response> {
    let tmp_path = std::env::temp_dir().join(format!("ai-relay-gateway-backup-{}.sqlite", uuid::Uuid::new_v4()));
    backup_sqlite_to(&state.db, &tmp_path).await?;
    let bytes = tokio::fs::read(&tmp_path).await.map_err(|e| AdminError::internal(format!("failed reading backup file: {e}")))?;
    let _ = tokio::fs::remove_file(&tmp_path).await;
    audit.log("backup.sqlite", "database", None, &format!("downloaded SQLite backup ({} bytes)", bytes.len())).await;
    let mut res = bytes.into_response();
    res.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("application/x-sqlite3"));
    res.headers_mut().insert(CONTENT_DISPOSITION, HeaderValue::from_static("attachment; filename=\"ai-relay-gateway-backup.sqlite\""));
    Ok(res)
}
async fn download_config_backup(State(state): State<AppState>, audit: Audit) -> AdminResult<impl IntoResponse> {
    let bundle = export_config_bundle(&state.db).await?;
    audit.log("backup.config", "config", None, "exported JSON configuration bundle").await;
    Ok(Json(bundle))
}
async fn upload_config_restore(State(state): State<AppState>, audit: Audit, Json(bundle): Json<ConfigBackupBundle>) -> JsonResult {
    let restore_task = tokio::spawn(async move {
        let state_guard = state.gateway_key_state_lock.lock().await;
        let mut bundle = bundle;
        let current = state.runtime.config.load_full();
        for key in &mut bundle.gateway_keys {
            if let Some(local) = current.gateway_keys.get(&key.key_hash) {
                if key.spend_limit_nano_usd.is_some() && key.disabled_reason.as_deref() != Some("manual") && state.runtime.pending_unknown_costs.contains_key(&local.id) {
                    key.enabled = false;
                    key.disabled_reason = Some("unknown_cost".into());
                }
            }
        }
        restore_config_bundle(&state.db, &bundle, state.config.allow_private_upstreams).await.map_err(|err| AdminError::bad(err.to_string()))?;
        state.reload_config_with_lock_held().await?;
        drop(state_guard);
        audit.log("restore.config", "config", None, &format!("restored {} providers and {} routes", bundle.providers.len(), bundle.routes.len())).await;
        Ok::<_, AdminError>((bundle.providers.len(), bundle.routes.len()))
    });
    let (providers, routes) = match restore_task.await {
        Ok(result) => result?,
        Err(err) => {
            tracing::error!(error = %err, "configuration restore task failed");
            return Err(AdminError::internal("configuration restore task failed"));
        }
    };
    Ok(Json(json!({"ok": true, "providers": providers, "routes": routes})))
}

async fn trigger_maintenance(State(state): State<AppState>, audit: Audit) -> AdminResult<impl IntoResponse> {
    let report = run_full_maintenance(&state).await?;
    audit.log("maintenance.run", "system", None, "ran manual maintenance cycle").await;
    Ok(Json(report))
}
/// Live admin SSE stream (`GET /api/admin/events`) delivering real-time request logs and key state changes.
async fn live_events_sse(State(state): State<AppState>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = state.events_tx.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok(ev) => {
            let data = serde_json::to_string(&ev).unwrap_or_else(|_| "{}".to_string());
            Some(Ok(Event::default().event(ev.kind).data(data)))
        }
        Err(_) => None,
    });
    Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15)).text("ping"))
}
