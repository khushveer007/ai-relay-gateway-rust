use std::convert::Infallible;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderValue};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::Stream;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{QueryBuilder, Row, Sqlite};
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;

use crate::admin::{extract_client_ip, AdminError, AdminResult};
use crate::background::run_full_maintenance;
use crate::db::models::{now_ms, AuditLogRow, KeyStatus, RequestLogRow};
use crate::db::{
    backup_sqlite_to, bump_config_version, export_config_bundle, parse_settings_rows, record_audit,
    restore_config_bundle, ConfigBackupBundle,
};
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
    let rows = sqlx::query("SELECT key, value FROM settings")
        .fetch_all(&state.db)
        .await?;
    Ok(Json(parse_settings_rows(&rows)))
}

#[derive(Debug, Deserialize)]
struct UpdateSettingsBody {
    log_retention_days: Option<i64>,
    max_attempts: Option<i64>,
    balance_refresh_hours: Option<f64>,
    model_refresh_hours: Option<f64>,
    health_check_interval_s: Option<i64>,
    request_timeout_ms: Option<i64>,
    stream_idle_timeout_ms: Option<i64>,
    retry_budget_percent: Option<i64>,
    retry_base_backoff_ms: Option<i64>,
    keep_retrying_pending_requests: Option<bool>,
}

async fn update_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UpdateSettingsBody>,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    let cur = state.runtime.config.load_full().settings.clone();

    let pairs: Vec<(&str, String)> = vec![
        (
            "log_retention_days",
            body.log_retention_days
                .unwrap_or(cur.log_retention_days)
                .clamp(1, 365)
                .to_string(),
        ),
        (
            "max_attempts",
            body.max_attempts
                .unwrap_or(cur.max_attempts)
                .clamp(1, 40)
                .to_string(),
        ),
        (
            "balance_refresh_hours",
            body.balance_refresh_hours
                .unwrap_or(cur.balance_refresh_hours)
                .clamp(0.5, 168.0)
                .to_string(),
        ),
        (
            "model_refresh_hours",
            body.model_refresh_hours
                .unwrap_or(cur.model_refresh_hours)
                .clamp(0.5, 168.0)
                .to_string(),
        ),
        (
            "health_check_interval_s",
            body.health_check_interval_s
                .unwrap_or(cur.health_check_interval_s)
                .clamp(30, 86_400)
                .to_string(),
        ),
        (
            "request_timeout_ms",
            body.request_timeout_ms
                .unwrap_or(cur.request_timeout_ms)
                .clamp(5_000, 600_000)
                .to_string(),
        ),
        (
            "stream_idle_timeout_ms",
            body.stream_idle_timeout_ms
                .unwrap_or(cur.stream_idle_timeout_ms)
                .clamp(5_000, 600_000)
                .to_string(),
        ),
        (
            "retry_budget_percent",
            body.retry_budget_percent
                .unwrap_or(cur.retry_budget_percent)
                .clamp(0, 100)
                .to_string(),
        ),
        (
            "retry_base_backoff_ms",
            body.retry_base_backoff_ms
                .unwrap_or(cur.retry_base_backoff_ms)
                .clamp(20, 5_000)
                .to_string(),
        ),
        (
            "keep_retrying_pending_requests",
            body.keep_retrying_pending_requests
                .unwrap_or(cur.keep_retrying_pending_requests)
                .to_string(),
        ),
    ];

    let mut tx = state.db.begin().await?;
    for (k, v) in &pairs {
        sqlx::query(
            "INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )
        .bind(k)
        .bind(v)
        .execute(&mut *tx)
        .await?;
    }
    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    state.reload_config().await?;

    record_audit(
        &state.db,
        Some(&ip),
        "settings.update",
        Some("settings"),
        None,
        "updated system settings",
        "ok",
    )
    .await;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Debug, Deserialize)]
struct LogsQuery {
    limit: Option<i64>,
    before: Option<i64>,
    provider_id: Option<i64>,
    gateway_key_id: Option<i64>,
    status: Option<String>,
    model: Option<String>,
}

async fn list_logs(
    State(state): State<AppState>,
    Query(q): Query<LogsQuery>,
) -> AdminResult<impl IntoResponse> {
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new("SELECT * FROM request_logs");
    let mut has_where = false;

    let mut push_cond = |qb: &mut QueryBuilder<Sqlite>| {
        if has_where {
            qb.push(" AND ");
        } else {
            qb.push(" WHERE ");
            has_where = true;
        }
    };

    if let Some(before) = q.before {
        push_cond(&mut qb);
        qb.push("id < ").push_bind(before);
    }
    if let Some(pid) = q.provider_id {
        push_cond(&mut qb);
        qb.push("provider_id = ").push_bind(pid);
    }
    if let Some(gkid) = q.gateway_key_id {
        push_cond(&mut qb);
        qb.push("gateway_key_id = ").push_bind(gkid);
    }
    if let Some(ref st) = q.status {
        match st.as_str() {
            "ok" => {
                push_cond(&mut qb);
                qb.push("status >= 200 AND status < 300");
            }
            "error" => {
                push_cond(&mut qb);
                qb.push("(status < 200 OR status >= 300)");
            }
            "failover" => {
                push_cond(&mut qb);
                qb.push("failovers > 0");
            }
            _ => {}
        }
    }
    if let Some(ref model) = q.model {
        let trimmed = model.trim();
        if !trimmed.is_empty() {
            push_cond(&mut qb);
            qb.push("instr(lower(model), lower(")
                .push_bind(trimmed.to_string())
                .push(")) > 0");
        }
    }

    qb.push(" ORDER BY id DESC LIMIT ").push_bind(limit);
    let rows = qb.build().fetch_all(&state.db).await?;

    let logs: Vec<RequestLogRow> = rows
        .into_iter()
        .map(|r| {
            let attempts_str: Option<String> = r.get("attempts");
            let attempts = attempts_str
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_default();
            RequestLogRow {
                id: r.get("id"),
                ts: r.get("ts"),
                request_id: r.get("request_id"),
                gateway_key_id: r.get("gateway_key_id"),
                route_id: r.get("route_id"),
                format: r.get("format"),
                path: r.get("path"),
                model: r.get("model"),
                upstream_model: r.get("upstream_model"),
                provider_id: r.get("provider_id"),
                key_id: r.get("key_id"),
                status: r.get("status"),
                stream: r.get::<i64, _>("stream") == 1,
                latency_ms: r.get("latency_ms"),
                gateway_overhead_ms: r.get("gateway_overhead_ms"),
                upstream_ttfb_ms: r.get("upstream_ttfb_ms"),
                ttfb_ms: r.get("ttfb_ms"),
                input_tokens: r.get("input_tokens"),
                output_tokens: r.get("output_tokens"),
                cache_tokens: r.get("cache_tokens"),
                cache_write_tokens: r.get("cache_write_tokens"),
                cost_nano_usd: r.get("cost_nano_usd"),
                cost_reason: r.get("cost_reason"),
                priced_model: r.get("priced_model"),
                price_match_type: r.get("price_match_type"),
                price_tier_threshold_tokens: r.get("price_tier_threshold_tokens"),
                cache_read_savings_nano_usd: r.get("cache_read_savings_nano_usd"),
                failovers: r.get("failovers"),
                attempts,
                error: r.get("error"),
            }
        })
        .collect();

    let next_before = if logs.len() as i64 == limit {
        logs.last().map(|l| l.id)
    } else {
        None
    };

    Ok(Json(json!({ "logs": logs, "next_before": next_before })))
}

#[derive(Debug, Deserialize)]
struct StatsQuery {
    range: Option<String>,
}

async fn get_stats(
    State(state): State<AppState>,
    Query(q): Query<StatsQuery>,
) -> AdminResult<impl IntoResponse> {
    let hours: i64 = match q.range.as_deref() {
        Some("1h") => 1,
        Some("7d") => 168,
        Some("30d") => 720,
        _ => 24,
    };
    let since = now_ms() - hours * 3_600_000;
    let bucket_ms: i64 = if hours <= 1 {
        5 * 60_000
    } else if hours <= 24 {
        3_600_000
    } else if hours <= 168 {
        6 * 3_600_000
    } else {
        24 * 3_600_000
    };

    let totals_row = sqlx::query(
        "SELECT COUNT(*) AS requests,
                COALESCE(SUM(CASE WHEN status >= 200 AND status < 300 THEN 1 ELSE 0 END), 0) AS ok,
                COALESCE(SUM(CASE WHEN failovers > 0 THEN 1 ELSE 0 END), 0) AS failovered,
                COALESCE(SUM(input_tokens), 0) AS input_tokens,
                COALESCE(SUM(output_tokens), 0) AS output_tokens,
                COALESCE(SUM(cache_tokens), 0) AS cache_tokens,
                COALESCE(SUM(cache_write_tokens), 0) AS cache_write_tokens,
                COALESCE(SUM(cost_nano_usd), 0) AS cost_nano_usd,
                COALESCE(SUM(cache_read_savings_nano_usd), 0) AS cache_savings_nano_usd,
                CAST(AVG(latency_ms) AS INTEGER) AS avg_latency,
                CAST(AVG(ttfb_ms) AS INTEGER) AS avg_ttfb,
                CAST(AVG(gateway_overhead_ms) AS INTEGER) AS avg_gateway_overhead
           FROM request_logs WHERE ts >= ?",
    )
    .bind(since)
    .fetch_one(&state.db)
    .await?;

    let totals = json!({
        "requests": totals_row.get::<i64, _>("requests"),
        "ok": totals_row.get::<i64, _>("ok"),
        "failovered": totals_row.get::<i64, _>("failovered"),
        "input_tokens": totals_row.get::<i64, _>("input_tokens"),
        "output_tokens": totals_row.get::<i64, _>("output_tokens"),
        "cache_tokens": totals_row.get::<i64, _>("cache_tokens"),
        "cache_write_tokens": totals_row.get::<i64, _>("cache_write_tokens"),
        "cost_nano_usd": totals_row.get::<i64, _>("cost_nano_usd"),
        "cache_savings_nano_usd": totals_row.get::<i64, _>("cache_savings_nano_usd"),
        "avg_latency": totals_row.get::<Option<i64>, _>("avg_latency"),
        "avg_ttfb": totals_row.get::<Option<i64>, _>("avg_ttfb"),
        "avg_gateway_overhead": totals_row.get::<Option<i64>, _>("avg_gateway_overhead"),
    });

    let by_provider_rows = sqlx::query(
        "SELECT provider_id, COUNT(*) AS requests,
                COALESCE(SUM(CASE WHEN status >= 200 AND status < 300 THEN 1 ELSE 0 END), 0) AS ok,
                COALESCE(SUM(input_tokens), 0) AS input_tokens,
                COALESCE(SUM(output_tokens), 0) AS output_tokens,
                COALESCE(SUM(cost_nano_usd), 0) AS cost_nano_usd,
                CAST(AVG(ttfb_ms) AS INTEGER) AS avg_ttfb
           FROM request_logs WHERE ts >= ? AND provider_id IS NOT NULL
          GROUP BY provider_id ORDER BY requests DESC",
    )
    .bind(since)
    .fetch_all(&state.db)
    .await?;
    let by_provider: Vec<Value> = by_provider_rows
        .iter()
        .map(|r| {
            json!({
                "provider_id": r.get::<i64, _>("provider_id"),
                "requests": r.get::<i64, _>("requests"),
                "ok": r.get::<i64, _>("ok"),
                "input_tokens": r.get::<i64, _>("input_tokens"),
                "output_tokens": r.get::<i64, _>("output_tokens"),
                "cost_nano_usd": r.get::<i64, _>("cost_nano_usd"),
                "avg_ttfb": r.get::<Option<i64>, _>("avg_ttfb"),
            })
        })
        .collect();

    let by_key_rows = sqlx::query(
        "SELECT key_id, COUNT(*) AS requests,
                COALESCE(SUM(input_tokens), 0) AS input_tokens,
                COALESCE(SUM(output_tokens), 0) AS output_tokens,
                MAX(ts) AS last_used
           FROM request_logs WHERE ts >= ? AND key_id IS NOT NULL GROUP BY key_id",
    )
    .bind(since)
    .fetch_all(&state.db)
    .await?;
    let by_key: Vec<Value> = by_key_rows
        .iter()
        .map(|r| {
            json!({
                "key_id": r.get::<i64, _>("key_id"),
                "requests": r.get::<i64, _>("requests"),
                "input_tokens": r.get::<i64, _>("input_tokens"),
                "output_tokens": r.get::<i64, _>("output_tokens"),
                "last_used": r.get::<Option<i64>, _>("last_used"),
            })
        })
        .collect();

    let by_model_rows = sqlx::query(
        "SELECT model, COUNT(*) AS requests,
                COALESCE(SUM(input_tokens), 0) AS input_tokens,
                COALESCE(SUM(output_tokens), 0) AS output_tokens,
                COALESCE(SUM(cost_nano_usd), 0) AS cost_nano_usd
           FROM request_logs WHERE ts >= ? AND model IS NOT NULL
          GROUP BY model ORDER BY requests DESC LIMIT 20",
    )
    .bind(since)
    .fetch_all(&state.db)
    .await?;
    let by_model: Vec<Value> = by_model_rows
        .iter()
        .map(|r| {
            json!({
                "model": r.get::<String, _>("model"),
                "requests": r.get::<i64, _>("requests"),
                "input_tokens": r.get::<i64, _>("input_tokens"),
                "output_tokens": r.get::<i64, _>("output_tokens"),
                "cost_nano_usd": r.get::<i64, _>("cost_nano_usd"),
            })
        })
        .collect();

    let series_rows = sqlx::query(
        "SELECT CAST(ts / ?1 AS INTEGER) * ?1 AS bucket, COUNT(*) AS requests,
                COALESCE(SUM(CASE WHEN status >= 200 AND status < 300 THEN 0 ELSE 1 END), 0) AS errors,
                COALESCE(SUM(CASE WHEN failovers > 0 THEN 1 ELSE 0 END), 0) AS failovers,
                COALESCE(SUM(output_tokens), 0) AS output_tokens,
                COALESCE(SUM(input_tokens), 0) AS input_tokens,
                COALESCE(SUM(cache_tokens), 0) AS cache_tokens,
                COALESCE(SUM(cost_nano_usd), 0) AS cost_nano_usd,
                COALESCE(SUM(cache_read_savings_nano_usd), 0) AS cache_savings_nano_usd,
                CAST(AVG(latency_ms) AS INTEGER) AS avg_latency,
                CAST(AVG(ttfb_ms) AS INTEGER) AS avg_ttfb
           FROM request_logs WHERE ts >= ?2 GROUP BY bucket ORDER BY bucket",
    )
    .bind(bucket_ms)
    .bind(since)
    .fetch_all(&state.db)
    .await?;
    let series: Vec<Value> = series_rows
        .iter()
        .map(|r| {
            json!({
                "bucket": r.get::<i64, _>("bucket"),
                "requests": r.get::<i64, _>("requests"),
                "errors": r.get::<i64, _>("errors"),
                "failovers": r.get::<i64, _>("failovers"),
                "input_tokens": r.get::<i64, _>("input_tokens"),
                "output_tokens": r.get::<i64, _>("output_tokens"),
                "cache_tokens": r.get::<i64, _>("cache_tokens"),
                "cost_nano_usd": r.get::<i64, _>("cost_nano_usd"),
                "cache_savings_nano_usd": r.get::<i64, _>("cache_savings_nano_usd"),
                "avg_latency": r.get::<Option<i64>, _>("avg_latency"),
                "avg_ttfb": r.get::<Option<i64>, _>("avg_ttfb"),
            })
        })
        .collect();

    let action_rows = sqlx::query(
        "SELECT json_extract(a.value, '$.action') AS action, COUNT(*) AS count
           FROM request_logs r, json_each(r.attempts) a
          WHERE r.ts >= ? AND json_valid(r.attempts)
          GROUP BY action ORDER BY count DESC",
    )
    .bind(since)
    .fetch_all(&state.db)
    .await?;
    let actions: Vec<Value> = action_rows
        .iter()
        .map(|r| {
            json!({
                "action": r.get::<Option<String>, _>("action").unwrap_or_default(),
                "count": r.get::<i64, _>("count"),
            })
        })
        .collect();

    let key_fail_rows = sqlx::query(
        "SELECT json_extract(a.value, '$.key_id') AS key_id,
                json_extract(a.value, '$.action') AS action,
                COUNT(*) AS count
           FROM request_logs r, json_each(r.attempts) a
          WHERE r.ts >= ? AND json_valid(r.attempts) AND json_extract(a.value, '$.action') != 'OK'
          GROUP BY key_id, action",
    )
    .bind(since)
    .fetch_all(&state.db)
    .await?;
    let key_failures: Vec<Value> = key_fail_rows
        .iter()
        .map(|r| {
            json!({
                "key_id": r.get::<Option<i64>, _>("key_id").unwrap_or(0),
                "action": r.get::<Option<String>, _>("action").unwrap_or_default(),
                "count": r.get::<i64, _>("count"),
            })
        })
        .collect();

    Ok(Json(json!({
        "hours": hours,
        "bucket_ms": bucket_ms,
        "since": since,
        "totals": totals,
        "by_provider": by_provider,
        "by_key": by_key,
        "by_model": by_model,
        "series": series,
        "actions": actions,
        "key_failures": key_failures
    })))
}

async fn get_system_health(State(state): State<AppState>) -> AdminResult<impl IntoResponse> {
    let cfg = state.runtime.config.load_full();
    let now = now_ms();
    let mut providers_vec: Vec<_> = cfg.providers.values().collect();
    providers_vec.sort_by_key(|p| p.id);

    let mut provider_health = Vec::with_capacity(providers_vec.len());
    for p in providers_vec {
        let keys = cfg
            .keys_by_provider
            .get(&p.id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let mut active = 0usize;
        let mut exhausted = 0usize;
        let mut rate_limited = 0usize;
        let mut invalid = 0usize;
        let mut disabled = 0usize;
        let mut in_flight: u32 = 0;

        for k in keys {
            let kr = state.runtime.key_runtime(k);
            in_flight += kr.in_flight.load(Ordering::Relaxed);
            match kr.health().status {
                KeyStatus::Active => active += 1,
                KeyStatus::Exhausted => exhausted += 1,
                KeyStatus::RateLimited => rate_limited += 1,
                KeyStatus::Invalid => invalid += 1,
                KeyStatus::Disabled => disabled += 1,
            }
        }

        let circuit = state.runtime.provider_circuit(p.id).snapshot(p.id, now);
        provider_health.push(json!({
            "provider_id": p.id,
            "name": p.name,
            "base_url": p.base_url,
            "enabled": p.enabled,
            "cb_failure_threshold": p.cb_failure_threshold,
            "health_status": p.health_status,
            "last_health_check_at": p.last_health_check_at,
            "last_health_error": p.last_health_error,
            "circuit": circuit,
            "keys": {
                "total": keys.len(),
                "active": active,
                "exhausted": exhausted,
                "rate_limited": rate_limited,
                "invalid": invalid,
                "disabled": disabled,
                "in_flight": in_flight
            }
        }));
    }

    let db_size_bytes = std::fs::metadata(&state.config.database_path)
        .map(|m| m.len())
        .unwrap_or(0);
    let log_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM request_logs")
        .fetch_one(&state.db)
        .await
        .unwrap_or(0);

    Ok(Json(json!({
        "uptime_s": state.runtime.started_at.elapsed().as_secs(),
        "version": env!("CARGO_PKG_VERSION"),
        "config_version": cfg.version,
        "total_requests_since_boot": state.runtime.total_requests.load(Ordering::Relaxed),
        "db_size_bytes": db_size_bytes,
        "request_log_rows": log_count,
        "providers": provider_health
    })))
}

#[derive(Debug, Deserialize)]
struct AuditQuery {
    limit: Option<i64>,
}

async fn list_audit_logs(
    State(state): State<AppState>,
    Query(q): Query<AuditQuery>,
) -> AdminResult<impl IntoResponse> {
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let rows = sqlx::query("SELECT * FROM audit_logs ORDER BY id DESC LIMIT ?")
        .bind(limit)
        .fetch_all(&state.db)
        .await?;
    let logs: Vec<AuditLogRow> = rows
        .into_iter()
        .map(|r| AuditLogRow {
            id: r.get("id"),
            ts: r.get("ts"),
            actor: r.get("actor"),
            ip_address: r.get("ip_address"),
            action: r.get("action"),
            target_type: r.get("target_type"),
            target_id: r.get("target_id"),
            summary: r.get("summary"),
            status: r.get("status"),
        })
        .collect();
    Ok(Json(json!({ "logs": logs })))
}

async fn download_sqlite_backup(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AdminResult<Response> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    let tmp_path = std::env::temp_dir().join(format!(
        "ai-relay-gateway-backup-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    backup_sqlite_to(&state.db, &tmp_path).await?;
    let bytes = tokio::fs::read(&tmp_path)
        .await
        .map_err(|e| AdminError::internal(format!("failed reading backup file: {e}")))?;
    let _ = tokio::fs::remove_file(&tmp_path).await;

    record_audit(
        &state.db,
        Some(&ip),
        "backup.sqlite",
        Some("database"),
        None,
        &format!("downloaded SQLite backup ({} bytes)", bytes.len()),
        "ok",
    )
    .await;

    let mut res = bytes.into_response();
    res.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/x-sqlite3"),
    );
    res.headers_mut().insert(
        CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"ai-relay-gateway-backup.sqlite\""),
    );
    Ok(res)
}

async fn download_config_backup(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    let bundle = export_config_bundle(&state.db).await?;
    record_audit(
        &state.db,
        Some(&ip),
        "backup.config",
        Some("config"),
        None,
        "exported JSON configuration bundle",
        "ok",
    )
    .await;
    Ok(Json(bundle))
}

async fn upload_config_restore(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(bundle): Json<ConfigBackupBundle>,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    let restore_task = tokio::spawn(async move {
        let state_guard = state.gateway_key_state_lock.lock().await;
        let mut bundle = bundle;
        let current = state.runtime.config.load_full();
        for key in &mut bundle.gateway_keys {
            if let Some(local) = current.gateway_keys.get(&key.key_hash) {
                if key.spend_limit_nano_usd.is_some()
                    && key.disabled_reason.as_deref() != Some("manual")
                    && state.runtime.pending_unknown_costs.contains_key(&local.id)
                {
                    key.enabled = false;
                    key.disabled_reason = Some("unknown_cost".into());
                }
            }
        }
        restore_config_bundle(&state.db, &bundle, state.config.allow_private_upstreams)
            .await
            .map_err(|err| AdminError::bad(err.to_string()))?;
        state.reload_config_with_lock_held().await?;
        drop(state_guard);
        record_audit(
            &state.db,
            Some(&ip),
            "restore.config",
            Some("config"),
            None,
            &format!(
                "restored {} providers and {} routes",
                bundle.providers.len(),
                bundle.routes.len()
            ),
            "ok",
        )
        .await;
        Ok::<_, AdminError>((bundle.providers.len(), bundle.routes.len()))
    });
    let (providers, routes) = match restore_task.await {
        Ok(result) => result?,
        Err(err) => {
            tracing::error!(error = %err, "configuration restore task failed");
            return Err(AdminError::internal("configuration restore task failed"));
        }
    };
    Ok(Json(json!({
        "ok": true,
        "providers": providers,
        "routes": routes
    })))
}

async fn trigger_maintenance(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    let report = run_full_maintenance(&state).await?;
    record_audit(
        &state.db,
        Some(&ip),
        "maintenance.run",
        Some("system"),
        None,
        "ran manual maintenance cycle",
        "ok",
    )
    .await;
    Ok(Json(report))
}

/// Live admin SSE stream (`GET /api/admin/events`) delivering real-time request logs and key state changes.
async fn live_events_sse(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = state.events_tx.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok(ev) => {
            let data = serde_json::to_string(&ev).unwrap_or_else(|_| "{}".to_string());
            Some(Ok(Event::default().event(ev.kind).data(data)))
        }
        Err(_) => None,
    });
    Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("ping"),
    )
}
