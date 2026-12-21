pub mod models;

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use dashmap::DashMap;
use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqlitePool};

use crate::domain::pricing::{build_price_index, PriceAlias, PriceIndex, PriceRecord};
use models::*;

const DAY_MS: i64 = 86_400_000;

/// Hashes identify incoming requests and row IDs identify completed requests.
/// Reload both indexes together. A charge only mutates one key in the live map.
#[derive(Debug, Clone, Default)]
pub struct GatewayKeyIndex {
    ids_by_hash: HashMap<String, i64>,
    pub(crate) by_id: DashMap<i64, GatewayKey>,
}

impl FromIterator<GatewayKey> for GatewayKeyIndex {
    fn from_iter<T: IntoIterator<Item = GatewayKey>>(keys: T) -> Self {
        let mut index = Self::default();
        for key in keys {
            index.ids_by_hash.insert(key.key_hash.clone(), key.id);
            index.by_id.insert(key.id, key);
        }
        index
    }
}

impl GatewayKeyIndex {
    /// Return an owned key so a request cannot hold a map guard across I/O.
    pub fn get(&self, hash: &str) -> Option<GatewayKey> {
        let id = self.ids_by_hash.get(hash)?;
        self.by_id.get(id).map(|key| key.clone())
    }
}

/// In-memory routing and pricing snapshot with per-key spend state.
#[derive(Debug, Clone)]
pub struct ConfigSnapshot {
    pub version: i64,
    pub providers: HashMap<i64, Provider>,
    pub keys_by_provider: HashMap<i64, Vec<ProviderKey>>,
    pub routes: Vec<Route>,
    pub rules: Vec<ErrorRule>,
    pub gateway_keys: GatewayKeyIndex,
    pub settings: Settings,
    pub prices: PriceIndex,
}

/// Initialize the SQLite WAL connection pool and apply embedded migrations.
pub async fn init_pool(database_path: &Path, max_connections: u32) -> Result<SqlitePool> {
    if let Some(parent) = database_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).with_context(|| {
                format!("failed to create database directory {}", parent.display())
            })?;
        }
    }

    let url = format!("sqlite://{}?mode=rwc", database_path.display());
    let opts = SqliteConnectOptions::from_str(&url)?
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_millis(5_000))
        .pragma("temp_store", "MEMORY")
        .pragma("cache_size", "-16000");

    let pool = SqlitePoolOptions::new()
        .max_connections(max_connections)
        .acquire_timeout(Duration::from_secs(10))
        .connect_with(opts)
        .await
        .with_context(|| {
            format!(
                "failed to open SQLite database at {}",
                database_path.display()
            )
        })?;

    run_migrations(&pool).await?;
    Ok(pool)
}

pub async fn run_migrations(pool: &SqlitePool) -> Result<()> {
    sqlx::migrate!("./migrations")
        .run(pool)
        .await
        .context("failed to apply SQLite migrations")?;
    Ok(())
}

/// Load the full configuration snapshot from SQLite.
pub async fn load_config(pool: &SqlitePool) -> Result<ConfigSnapshot> {
    let provider_rows = sqlx::query("SELECT * FROM providers ORDER BY id")
        .fetch_all(pool)
        .await?;
    let key_rows = sqlx::query("SELECT * FROM provider_keys ORDER BY provider_id, priority, id")
        .fetch_all(pool)
        .await?;
    let route_rows = sqlx::query("SELECT * FROM routes ORDER BY position, id")
        .fetch_all(pool)
        .await?;
    let rp_rows = sqlx::query(
        "SELECT route_id, provider_id FROM route_providers ORDER BY route_id, position",
    )
    .fetch_all(pool)
    .await?;
    let rule_rows = sqlx::query(
        "SELECT * FROM error_rules WHERE enabled = 1 ORDER BY (provider_id IS NULL), priority, id",
    )
    .fetch_all(pool)
    .await?;
    let gk_rows = sqlx::query("SELECT * FROM gateway_keys ORDER BY id")
        .fetch_all(pool)
        .await?;
    let settings_rows = sqlx::query("SELECT key, value FROM settings")
        .fetch_all(pool)
        .await?;
    let price_rows = sqlx::query("SELECT * FROM model_prices")
        .fetch_all(pool)
        .await?;
    let alias_rows = sqlx::query("SELECT upstream_model, priced_model FROM model_price_aliases")
        .fetch_all(pool)
        .await?;

    let mut providers = HashMap::with_capacity(provider_rows.len());
    for r in provider_rows {
        let p = parse_provider_row(&r);
        providers.insert(p.id, p);
    }

    let mut keys_by_provider: HashMap<i64, Vec<ProviderKey>> = HashMap::new();
    for r in key_rows {
        let k = parse_key_row(&r);
        keys_by_provider.entry(k.provider_id).or_default().push(k);
    }

    let mut chain_map: HashMap<i64, Vec<i64>> = HashMap::new();
    for r in rp_rows {
        let rid: i64 = r.get("route_id");
        let pid: i64 = r.get("provider_id");
        chain_map.entry(rid).or_default().push(pid);
    }

    let routes: Vec<Route> = route_rows
        .into_iter()
        .map(|r| {
            let id: i64 = r.get("id");
            let patterns_str: String = r.get("model_patterns");
            let model_patterns = serde_json::from_str(&patterns_str).unwrap_or_default();
            Route {
                id,
                name: r.get("name"),
                model_patterns,
                is_default: r.get::<i64, _>("is_default") == 1,
                position: r.get("position"),
                provider_ids: chain_map.remove(&id).unwrap_or_default(),
            }
        })
        .collect();

    let rules: Vec<ErrorRule> = rule_rows.iter().map(parse_rule_row).collect();

    let gateway_keys = gk_rows.iter().map(parse_gateway_key_row).collect();

    let settings = parse_settings_rows(&settings_rows);

    let price_records: Vec<PriceRecord> = price_rows.iter().map(parse_price_row).collect();
    let price_aliases: Vec<PriceAlias> = alias_rows
        .iter()
        .map(|r| PriceAlias {
            upstream_model: r.get("upstream_model"),
            priced_model: r.get("priced_model"),
        })
        .collect();
    let prices = build_price_index(&price_records, &price_aliases);

    Ok(ConfigSnapshot {
        version: settings.config_version,
        providers,
        keys_by_provider,
        routes,
        rules,
        gateway_keys,
        settings,
        prices,
    })
}

pub fn parse_provider_row(r: &sqlx::sqlite::SqliteRow) -> Provider {
    let formats_str: String = r.get("formats");
    let formats: Vec<WireFormat> = serde_json::from_str(&formats_str).unwrap_or_default();
    let model_map_str: String = r.get("model_map");
    let model_map: BTreeMap<String, String> =
        serde_json::from_str(&model_map_str).unwrap_or_default();
    let models_str: String = r.get("models");
    let models: Vec<String> = serde_json::from_str(&models_str).unwrap_or_default();
    let headers_str: String = r.get("extra_headers");
    let extra_headers: BTreeMap<String, String> =
        serde_json::from_str(&headers_str).unwrap_or_default();

    let ks: String = r.get("key_strategy");
    let bm: String = r.get("balance_mode");
    let rm: String = r.get("recheck_mode");
    let pm: String = r.get("protocol_mode");
    let divisor: f64 = r.get("balance_divisor");

    Provider {
        id: r.get("id"),
        name: r.get("name"),
        provider_type: r.get("provider_type"),
        base_url: r.get("base_url"),
        formats,
        protocol_mode: ProtocolMode::parse(&pm).unwrap_or(ProtocolMode::Passthrough),
        key_strategy: KeyStrategy::parse(&ks).unwrap_or(KeyStrategy::Sequential),
        model_map,
        models,
        models_fetched_at: r.get("models_fetched_at"),
        model_allowlist: r.get::<i64, _>("model_allowlist") == 1,
        balance_mode: BalanceMode::parse(&bm).unwrap_or(BalanceMode::Standard),
        balance_path: r.get("balance_path"),
        balance_field: r.get("balance_field"),
        balance_divisor: if divisor.is_finite() && divisor > 0.0 {
            divisor
        } else {
            1.0
        },
        recheck_mode: RecheckMode::parse(&rm).unwrap_or(RecheckMode::Auto),
        recheck_hours: r.get("recheck_hours"),
        test_model: r.get("test_model"),
        parse_usage: r.get::<i64, _>("parse_usage") == 1,
        supports_streaming: r.get::<i64, _>("supports_streaming") == 1,
        timeout_ms: r.get("timeout_ms"),
        stream_idle_timeout_ms: r.get("stream_idle_timeout_ms"),
        max_concurrency: r.get("max_concurrency"),
        cb_failure_threshold: r.get("cb_failure_threshold"),
        cb_cooldown_s: r.get("cb_cooldown_s"),
        extra_headers,
        enabled: r.get::<i64, _>("enabled") == 1,
        health_status: r.get("health_status"),
        last_health_check_at: r.get("last_health_check_at"),
        last_health_error: r.get("last_health_error"),
        created_at: r.get("created_at"),
    }
}

pub fn parse_key_row(r: &sqlx::sqlite::SqliteRow) -> ProviderKey {
    let status_s: String = r.get("status");
    ProviderKey {
        id: r.get("id"),
        provider_id: r.get("provider_id"),
        alias: r.get("alias"),
        key_enc: r.get("key_enc"),
        key_version: r.get("key_version"),
        key_hint: r.get("key_hint"),
        priority: r.get("priority"),
        weight: r.get::<i64, _>("weight").max(1),
        max_concurrency: r.get("max_concurrency"),
        status: KeyStatus::parse(&status_s),
        status_reason: r.get("status_reason"),
        status_code: r.get("status_code"),
        status_changed_at: r.get("status_changed_at"),
        cooldown_until: r.get("cooldown_until"),
        next_recheck_at: r.get("next_recheck_at"),
        balance: r.get("balance"),
        balance_checked_at: r.get("balance_checked_at"),
        created_at: r.get("created_at"),
    }
}

pub fn parse_rule_row(r: &sqlx::sqlite::SqliteRow) -> ErrorRule {
    let action_s: String = r.get("action");
    let origin_s: String = r.get("origin");
    ErrorRule {
        id: r.get("id"),
        provider_id: r.get("provider_id"),
        priority: r.get("priority"),
        status_codes: r.get("status_codes"),
        body_regex: r.get("body_regex"),
        action: ErrorAction::parse(&action_s).unwrap_or(ErrorAction::UpstreamError),
        cooldown_s: r.get("cooldown_s"),
        note: r.get("note"),
        enabled: r.get::<i64, _>("enabled") == 1,
        origin: RuleOrigin::parse(&origin_s),
    }
}

pub fn parse_gateway_key_row(r: &sqlx::sqlite::SqliteRow) -> GatewayKey {
    let model_map: String = r.get("model_map");
    GatewayKey {
        id: r.get("id"),
        name: r.get("name"),
        key_hash: r.get("key_hash"),
        key_prefix: r.get("key_prefix"),
        route_id: r.get("route_id"),
        model_map: serde_json::from_str(&model_map).unwrap_or_default(),
        rpm_limit: r.get("rpm_limit"),
        max_concurrency: r.get("max_concurrency"),
        spend_limit_nano_usd: r.get("spend_limit_nano_usd"),
        spend_total_nano_usd: r.get("spend_total_nano_usd"),
        enabled: r.get::<i64, _>("enabled") == 1,
        disabled_reason: r.get("disabled_reason"),
        last_used_at: r.get("last_used_at"),
        created_at: r.get("created_at"),
    }
}

pub fn parse_settings_rows(rows: &[sqlx::sqlite::SqliteRow]) -> Settings {
    let mut map: HashMap<String, String> = HashMap::with_capacity(rows.len());
    for r in rows {
        map.insert(r.get("key"), r.get("value"));
    }
    let def = Settings::default();
    Settings {
        log_retention_days: map
            .get("log_retention_days")
            .and_then(|v| v.parse().ok())
            .unwrap_or(def.log_retention_days),
        max_attempts: map
            .get("max_attempts")
            .and_then(|v| v.parse().ok())
            .unwrap_or(def.max_attempts),
        balance_refresh_hours: map
            .get("balance_refresh_hours")
            .and_then(|v| v.parse().ok())
            .unwrap_or(def.balance_refresh_hours),
        model_refresh_hours: map
            .get("model_refresh_hours")
            .and_then(|v| v.parse().ok())
            .unwrap_or(def.model_refresh_hours),
        health_check_interval_s: map
            .get("health_check_interval_s")
            .and_then(|v| v.parse().ok())
            .unwrap_or(def.health_check_interval_s),
        request_timeout_ms: map
            .get("request_timeout_ms")
            .and_then(|v| v.parse().ok())
            .unwrap_or(def.request_timeout_ms),
        stream_idle_timeout_ms: map
            .get("stream_idle_timeout_ms")
            .and_then(|v| v.parse().ok())
            .unwrap_or(def.stream_idle_timeout_ms),
        retry_budget_percent: map
            .get("retry_budget_percent")
            .and_then(|v| v.parse().ok())
            .unwrap_or(def.retry_budget_percent),
        retry_base_backoff_ms: map
            .get("retry_base_backoff_ms")
            .and_then(|v| v.parse().ok())
            .unwrap_or(def.retry_base_backoff_ms),
        keep_retrying_pending_requests: map
            .get("keep_retrying_pending_requests")
            .and_then(|v| match v.trim().to_ascii_lowercase().as_str() {
                "true" | "1" => Some(true),
                "false" | "0" => Some(false),
                _ => None,
            })
            .unwrap_or(def.keep_retrying_pending_requests),
        config_version: map
            .get("config_version")
            .and_then(|v| v.parse().ok())
            .unwrap_or(def.config_version),
    }
}

pub fn parse_price_row(r: &sqlx::sqlite::SqliteRow) -> PriceRecord {
    let cb: String = r.get("catalog_base");
    let ob: String = r.get("override_base");
    let ct: String = r.get("catalog_tier");
    let ot: String = r.get("override_tier");
    PriceRecord {
        model: r.get("model"),
        catalog_imported: r.get::<i64, _>("catalog_imported") == 1,
        catalog_base: serde_json::from_str(&cb).unwrap_or_default(),
        override_base: serde_json::from_str(&ob).unwrap_or_default(),
        catalog_tier: serde_json::from_str(&ct).unwrap_or_default(),
        override_tier: serde_json::from_str(&ot).unwrap_or_default(),
    }
}

pub async fn bump_config_version(tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>) -> Result<()> {
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES ('config_version', '1')
         ON CONFLICT(key) DO UPDATE SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT)",
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Persist a key state transition with SQL guard against overwriting `invalid`/`disabled` unless forced.
pub async fn persist_key_patch(
    pool: &SqlitePool,
    key_id: i64,
    patch: &KeyStatePatch,
    now: i64,
    force: bool,
) -> Result<bool> {
    let mut tx = pool.begin().await?;
    let sql = if force {
        "UPDATE provider_keys
            SET status = ?, status_reason = ?, status_code = ?, cooldown_until = ?, next_recheck_at = ?, status_changed_at = ?
          WHERE id = ?"
    } else {
        "UPDATE provider_keys
            SET status = ?, status_reason = ?, status_code = ?, cooldown_until = ?, next_recheck_at = ?, status_changed_at = ?
          WHERE id = ? AND status NOT IN ('invalid', 'disabled')"
    };
    let res = sqlx::query(sql)
        .bind(patch.status.as_str())
        .bind(&patch.status_reason)
        .bind(patch.status_code)
        .bind(patch.cooldown_until)
        .bind(patch.next_recheck_at)
        .bind(now)
        .bind(key_id)
        .execute(&mut *tx)
        .await?;
    let changed = res.rows_affected() > 0;
    if changed {
        bump_config_version(&mut tx).await?;
    }
    tx.commit().await?;
    Ok(changed)
}

/// Insert a batch of request log entries in a single transaction.
pub async fn insert_request_logs_batch(
    pool: &SqlitePool,
    entries: &[RequestLogEntry],
) -> Result<Vec<GatewayKeySpendUpdate>> {
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let mut tx = pool.begin().await?;
    let mut spend_updates = Vec::with_capacity(entries.len());
    for e in entries {
        let attempts_json = serde_json::to_string(&e.attempts).unwrap_or_else(|_| "[]".to_string());
        let err_truncated = e
            .error
            .as_deref()
            .map(|s| s.chars().take(500).collect::<String>());
        sqlx::query(
            "INSERT INTO request_logs (
                ts, request_id, gateway_key_id, route_id, format, path, model, upstream_model,
                provider_id, key_id, status, stream, latency_ms, gateway_overhead_ms,
                upstream_ttfb_ms, ttfb_ms, input_tokens, output_tokens, cache_tokens,
                cache_write_tokens, cost_nano_usd, cost_reason, priced_model, price_match_type,
                price_tier_threshold_tokens, cache_read_savings_nano_usd, failovers, attempts, error
            ) VALUES (
                ?, ?, ?, ?, ?, ?, ?, ?,
                ?, ?, ?, ?, ?, ?,
                ?, ?, ?, ?, ?,
                ?, ?, ?, ?, ?,
                ?, ?, ?, ?, ?
            )",
        )
        .bind(e.ts)
        .bind(&e.request_id)
        .bind(e.gateway_key_id)
        .bind(e.route_id)
        .bind(&e.format)
        .bind(&e.path)
        .bind(&e.model)
        .bind(&e.upstream_model)
        .bind(e.provider_id)
        .bind(e.key_id)
        .bind(e.status as i64)
        .bind(if e.stream { 1i64 } else { 0i64 })
        .bind(e.latency_ms)
        .bind(e.gateway_overhead_ms)
        .bind(e.upstream_ttfb_ms)
        .bind(e.ttfb_ms)
        .bind(e.input_tokens)
        .bind(e.output_tokens)
        .bind(e.cache_tokens)
        .bind(e.cache_write_tokens)
        .bind(e.cost_nano_usd)
        .bind(&e.cost_reason)
        .bind(&e.priced_model)
        .bind(&e.price_match_type)
        .bind(e.price_tier_threshold_tokens)
        .bind(e.cache_read_savings_nano_usd)
        .bind(e.failovers)
        .bind(attempts_json)
        .bind(err_truncated)
        .execute(&mut *tx)
        .await?;

        if let Some(gk_id) = e.gateway_key_id {
            if !e.upstream_completed {
                sqlx::query("UPDATE gateway_keys SET last_used_at = ? WHERE id = ?")
                    .bind(e.ts)
                    .bind(gk_id)
                    .execute(&mut *tx)
                    .await?;
                continue;
            }

            if let Some(row) = sqlx::query(
                "SELECT enabled, spend_limit_nano_usd, spend_total_nano_usd, disabled_reason
                 FROM gateway_keys WHERE id = ?",
            )
            .bind(gk_id)
            .fetch_optional(&mut *tx)
            .await?
            {
                let current_reason: Option<String> = row.get("disabled_reason");
                let total = row
                    .get::<i64, _>("spend_total_nano_usd")
                    .saturating_add(e.cost_nano_usd.unwrap_or_default().max(0));
                let disabled_reason = gateway_key_disabled_reason(
                    current_reason.as_deref() == Some("manual")
                        || (current_reason.is_none() && row.get::<i64, _>("enabled") == 0),
                    current_reason.as_deref() == Some("unknown_cost") || e.unknown_upstream_cost,
                    row.get("spend_limit_nano_usd"),
                    total,
                );
                sqlx::query(
                    "UPDATE gateway_keys
                     SET last_used_at = ?, spend_total_nano_usd = ?, enabled = ?, disabled_reason = ?
                     WHERE id = ?",
                )
                .bind(e.ts)
                .bind(total)
                .bind(disabled_reason.is_none())
                .bind(disabled_reason)
                .bind(gk_id)
                .execute(&mut *tx)
                .await?;

                spend_updates.push(GatewayKeySpendUpdate {
                    gateway_key_id: gk_id,
                    spend_total_nano_usd: total,
                    disabled_reason,
                });
            }
        }
    }
    tx.commit().await?;
    Ok(spend_updates)
}

/// Persist a fail-closed gateway-key state when completed request accounting could not be recorded.
pub async fn lock_gateway_key_for_unknown_cost(
    pool: &SqlitePool,
    gateway_key_id: i64,
) -> Result<()> {
    sqlx::query(
        "UPDATE gateway_keys
         SET enabled = 0, disabled_reason = 'unknown_cost'
         WHERE id = ?
           AND spend_limit_nano_usd IS NOT NULL
           AND COALESCE(disabled_reason, '') <> 'manual'",
    )
    .bind(gateway_key_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Record an audit log entry.
pub async fn record_audit(
    pool: &SqlitePool,
    ip: Option<&str>,
    action: &str,
    target_type: Option<&str>,
    target_id: Option<&str>,
    summary: &str,
    status: &str,
) {
    let res = sqlx::query(
        "INSERT INTO audit_logs (ts, actor, ip_address, action, target_type, target_id, summary, status)
         VALUES (?, 'admin', ?, ?, ?, ?, ?, ?)",
    )
    .bind(now_ms())
    .bind(ip)
    .bind(action)
    .bind(target_type)
    .bind(target_id)
    .bind(summary.chars().take(500).collect::<String>())
    .bind(status)
    .execute(pool)
    .await;
    if let Err(err) = res {
        tracing::warn!(error = %err, action, "failed to write audit log");
    }
}

/// Create a server-side admin session row.
pub async fn create_admin_session(
    pool: &SqlitePool,
    token_hash: &str,
    csrf_token: &str,
    ttl_secs: u64,
    ip: Option<&str>,
    user_agent: Option<&str>,
) -> Result<()> {
    let now = now_ms();
    let expires_at = now + (ttl_secs as i64) * 1000;
    sqlx::query(
        "INSERT INTO admin_sessions (token_hash, csrf_token, created_at, expires_at, last_seen_at, ip_address, user_agent)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(token_hash)
    .bind(csrf_token)
    .bind(now)
    .bind(expires_at)
    .bind(now)
    .bind(ip)
    .bind(user_agent.map(|s| s.chars().take(200).collect::<String>()))
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get_admin_session(
    pool: &SqlitePool,
    token_hash: &str,
) -> Result<Option<AdminSession>> {
    let row = sqlx::query(
        "SELECT token_hash, csrf_token, created_at, expires_at, last_seen_at, ip_address, user_agent
           FROM admin_sessions WHERE token_hash = ?",
    )
    .bind(token_hash)
    .fetch_optional(pool)
    .await?;

    let Some(r) = row else {
        return Ok(None);
    };
    let expires_at: i64 = r.get("expires_at");
    if expires_at <= now_ms() {
        let _ = delete_admin_session(pool, token_hash).await;
        return Ok(None);
    }
    Ok(Some(AdminSession {
        token_hash: r.get("token_hash"),
        csrf_token: r.get("csrf_token"),
        created_at: r.get("created_at"),
        expires_at,
        last_seen_at: r.get("last_seen_at"),
        ip_address: r.get("ip_address"),
        user_agent: r.get("user_agent"),
    }))
}

pub async fn delete_admin_session(pool: &SqlitePool, token_hash: &str) -> Result<()> {
    sqlx::query("DELETE FROM admin_sessions WHERE token_hash = ?")
        .bind(token_hash)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn purge_expired_sessions(pool: &SqlitePool) -> Result<u64> {
    let res = sqlx::query("DELETE FROM admin_sessions WHERE expires_at <= ?")
        .bind(now_ms())
        .execute(pool)
        .await?;
    Ok(res.rows_affected())
}

/// Roll up completed UTC days from `request_logs` into `daily_cost_rollup` atomically.
pub async fn rollup_completed_days(pool: &SqlitePool, reference_ms: i64) -> Result<()> {
    let midnight = (reference_ms / DAY_MS) * DAY_MS;
    let mut tx = pool.begin().await?;
    sqlx::query(
        "WITH bounds AS (
            SELECT before_day_ms, through_request_id, MAX(before_day_ms, ?1) AS next_day_ms,
                   MAX(through_request_id, COALESCE((SELECT MAX(id) FROM request_logs), 0)) AS next_request_id
            FROM cost_rollup_progress WHERE id = 1
        ), delta AS (
            SELECT logs.* FROM bounds JOIN request_logs AS logs
              ON logs.id <= through_request_id AND logs.ts >= before_day_ms AND logs.ts < next_day_ms
            UNION ALL
            SELECT logs.* FROM bounds JOIN request_logs AS logs
              ON logs.id > through_request_id AND logs.id <= next_request_id AND logs.ts < next_day_ms
        )
        INSERT INTO daily_cost_rollup (
            day_start_ms, upstream_model, provider_id, gateway_key_id, request_count,
            priced_count, unpriced_count, no_usage_count, legacy_count, cost_nano_usd,
            cache_read_tokens, cache_write_tokens, cache_read_savings_nano_usd, cache_savings_known_count
        )
        SELECT ts - ts % 86400000, COALESCE(upstream_model, ''), COALESCE(provider_id, 0), COALESCE(gateway_key_id, 0),
               COUNT(*), COUNT(cost_nano_usd),
               COUNT(CASE WHEN cost_nano_usd IS NULL AND cost_reason = 'unpriced' THEN 1 END),
               COUNT(CASE WHEN cost_nano_usd IS NULL AND cost_reason = 'no_usage' THEN 1 END),
               COUNT(CASE WHEN cost_nano_usd IS NULL AND cost_reason IS NULL THEN 1 END),
               COALESCE(SUM(cost_nano_usd), 0), COALESCE(SUM(cache_tokens), 0), COALESCE(SUM(cache_write_tokens), 0),
               COALESCE(SUM(cache_read_savings_nano_usd), 0), COUNT(cache_read_savings_nano_usd)
        FROM delta
        GROUP BY 1, 2, 3, 4
        ON CONFLICT (day_start_ms, upstream_model, provider_id, gateway_key_id) DO UPDATE SET
            request_count = request_count + excluded.request_count,
            priced_count = priced_count + excluded.priced_count,
            unpriced_count = unpriced_count + excluded.unpriced_count,
            no_usage_count = no_usage_count + excluded.no_usage_count,
            legacy_count = legacy_count + excluded.legacy_count,
            cost_nano_usd = cost_nano_usd + excluded.cost_nano_usd,
            cache_read_tokens = cache_read_tokens + excluded.cache_read_tokens,
            cache_write_tokens = cache_write_tokens + excluded.cache_write_tokens,
            cache_read_savings_nano_usd = cache_read_savings_nano_usd + excluded.cache_read_savings_nano_usd,
            cache_savings_known_count = cache_savings_known_count + excluded.cache_savings_known_count",
    )
    .bind(midnight)
    .execute(&mut *tx)
    .await?;

    let prog = sqlx::query(
        "UPDATE cost_rollup_progress
            SET before_day_ms = MAX(before_day_ms, ?1),
                through_request_id = MAX(through_request_id, COALESCE((SELECT MAX(id) FROM request_logs), 0))
          WHERE id = 1",
    )
    .bind(midnight)
    .execute(&mut *tx)
    .await?;
    if prog.rows_affected() != 1 {
        bail!("cost_rollup_progress row missing");
    }
    tx.commit().await?;
    Ok(())
}

/// Delete request logs older than `log_retention_days` that have been rolled up.
pub async fn cleanup_rolled_logs(pool: &SqlitePool, reference_ms: i64) -> Result<u64> {
    let retention_days: i64 =
        sqlx::query_scalar("SELECT value FROM settings WHERE key = 'log_retention_days'")
            .fetch_optional(pool)
            .await?
            .and_then(|v: String| v.parse::<i64>().ok())
            .unwrap_or(14)
            .max(1);

    let cutoff = ((reference_ms / DAY_MS) * DAY_MS) - retention_days * DAY_MS;
    let res = sqlx::query(
        "DELETE FROM request_logs
          WHERE ts < (SELECT MIN(before_day_ms, ?1) FROM cost_rollup_progress WHERE id = 1)
            AND id <= (SELECT through_request_id FROM cost_rollup_progress WHERE id = 1)",
    )
    .bind(cutoff)
    .execute(pool)
    .await?;
    Ok(res.rows_affected())
}

/// Create a consistent online SQLite backup using `VACUUM INTO`.
pub async fn backup_sqlite_to(pool: &SqlitePool, dest: &Path) -> Result<()> {
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    if dest.exists() {
        std::fs::remove_file(dest)?;
    }
    let path_str = dest
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("backup destination path is not valid UTF-8"))?;
    // VACUUM INTO takes a string literal; single-quote escape safely.
    let escaped = path_str.replace('\'', "''");
    sqlx::query(&format!("VACUUM INTO '{escaped}'"))
        .execute(pool)
        .await
        .context("SQLite VACUUM INTO backup failed")?;
    Ok(())
}

/// Re-encrypt all stored provider API keys from `old_secret` to `new_secret` atomically.
pub async fn rotate_encryption_key(
    pool: &SqlitePool,
    old_secret: &str,
    new_secret: &str,
) -> Result<usize> {
    if new_secret.len() < 16 {
        bail!("new encryption key must be at least 16 characters");
    }
    let rows = sqlx::query("SELECT id, key_enc, key_version FROM provider_keys ORDER BY id")
        .fetch_all(pool)
        .await?;
    let mut tx = pool.begin().await?;
    let mut count = 0usize;
    for r in rows {
        let id: i64 = r.get("id");
        let enc: String = r.get("key_enc");
        let ver: i64 = r.get("key_version");
        let plain = crate::crypto::decrypt_secret(&enc, old_secret)
            .with_context(|| format!("failed to decrypt provider_key id={id} with old key"))?;
        let re_enc = crate::crypto::encrypt_secret(plain.as_str(), new_secret)?;
        sqlx::query("UPDATE provider_keys SET key_enc = ?, key_version = ? WHERE id = ?")
            .bind(re_enc)
            .bind(ver + 1)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        count += 1;
    }
    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    Ok(count)
}

/// Serializable full configuration bundle for JSON backup/restore & legacy D1 migration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigBackupBundle {
    pub version: u32,
    pub exported_at: i64,
    pub providers: Vec<ProviderBackup>,
    pub routes: Vec<RouteBackup>,
    pub error_rules: Vec<ErrorRuleBackup>,
    pub gateway_keys: Vec<GatewayKeyBackup>,
    pub settings: BTreeMap<String, String>,
    #[serde(default)]
    pub model_prices: Vec<PriceRecord>,
    #[serde(default)]
    pub model_price_aliases: Vec<PriceAlias>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderBackup {
    pub name: String,
    #[serde(default = "default_provider_type")]
    pub provider_type: String,
    pub base_url: String,
    pub formats: Vec<WireFormat>,
    #[serde(default = "default_protocol_mode")]
    pub protocol_mode: ProtocolMode,
    pub key_strategy: KeyStrategy,
    #[serde(default)]
    pub model_map: BTreeMap<String, String>,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default)]
    pub model_allowlist: bool,
    #[serde(default = "default_balance_mode")]
    pub balance_mode: BalanceMode,
    pub balance_path: Option<String>,
    pub balance_field: Option<String>,
    #[serde(default = "default_one")]
    pub balance_divisor: f64,
    #[serde(default = "default_recheck_mode")]
    pub recheck_mode: RecheckMode,
    #[serde(default = "default_recheck_hours")]
    pub recheck_hours: f64,
    pub test_model: Option<String>,
    #[serde(default = "default_true")]
    pub parse_usage: bool,
    #[serde(default = "default_true")]
    pub supports_streaming: bool,
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: i64,
    #[serde(default = "default_idle_timeout_ms")]
    pub stream_idle_timeout_ms: i64,
    #[serde(default)]
    pub max_concurrency: i64,
    #[serde(default = "default_cb_threshold")]
    pub cb_failure_threshold: i64,
    #[serde(default = "default_cb_cooldown")]
    pub cb_cooldown_s: i64,
    #[serde(default)]
    pub extra_headers: BTreeMap<String, String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub keys: Vec<ProviderKeyBackup>,
}

fn default_provider_type() -> String {
    "relay".to_string()
}
fn default_protocol_mode() -> ProtocolMode {
    ProtocolMode::Passthrough
}
fn default_balance_mode() -> BalanceMode {
    BalanceMode::Standard
}
fn default_recheck_mode() -> RecheckMode {
    RecheckMode::Auto
}
fn default_one() -> f64 {
    1.0
}
fn default_recheck_hours() -> f64 {
    6.0
}
fn default_true() -> bool {
    true
}
fn default_timeout_ms() -> i64 {
    60_000
}
fn default_idle_timeout_ms() -> i64 {
    90_000
}
fn default_cb_threshold() -> i64 {
    0
}
fn default_cb_cooldown() -> i64 {
    60
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderKeyBackup {
    #[serde(default)]
    pub alias: String,
    /// Encrypted ciphertext (`key_enc`) — preserved across export/restore.
    pub key_enc: String,
    #[serde(default)]
    pub key_hint: String,
    #[serde(default)]
    pub priority: i64,
    #[serde(default = "default_weight")]
    pub weight: i64,
    pub max_concurrency: Option<i64>,
    #[serde(default = "default_key_status")]
    pub status: KeyStatus,
    pub status_reason: Option<String>,
    pub status_code: Option<i64>,
}

fn default_weight() -> i64 {
    1
}
fn default_key_status() -> KeyStatus {
    KeyStatus::Active
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteBackup {
    pub name: String,
    #[serde(default)]
    pub model_patterns: Vec<String>,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub position: i64,
    #[serde(default)]
    pub provider_names: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorRuleBackup {
    pub provider_name: Option<String>,
    #[serde(default = "default_rule_prio")]
    pub priority: i64,
    #[serde(default)]
    pub status_codes: String,
    pub body_regex: Option<String>,
    pub action: ErrorAction,
    pub cooldown_s: Option<i64>,
    pub note: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_origin")]
    pub origin: RuleOrigin,
}

fn default_rule_prio() -> i64 {
    100
}
fn default_origin() -> RuleOrigin {
    RuleOrigin::Rule
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GatewayKeyBackup {
    pub name: String,
    pub key_hash: String,
    pub key_prefix: String,
    pub route_name: Option<String>,
    #[serde(default)]
    pub model_map: BTreeMap<String, GatewayModelTargetBackup>,
    pub rpm_limit: Option<i64>,
    pub max_concurrency: Option<i64>,
    #[serde(default, with = "models::option_i64_as_string")]
    pub spend_limit_nano_usd: Option<i64>,
    #[serde(default, with = "models::i64_as_string")]
    pub spend_total_nano_usd: i64,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub disabled_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GatewayModelTargetBackup {
    pub provider_name: String,
    pub model: String,
}

/// Export configuration (with encrypted keys intact — never plaintext secrets).
pub async fn export_config_bundle(pool: &SqlitePool) -> Result<ConfigBackupBundle> {
    let cfg = load_config(pool).await?;
    let mut provider_name_by_id: HashMap<i64, String> = HashMap::new();
    let mut providers_vec: Vec<Provider> = cfg.providers.values().cloned().collect();
    providers_vec.sort_by_key(|p| p.id);

    let mut providers = Vec::with_capacity(providers_vec.len());
    for p in providers_vec {
        provider_name_by_id.insert(p.id, p.name.clone());
        let keys = cfg
            .keys_by_provider
            .get(&p.id)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|k| ProviderKeyBackup {
                alias: k.alias,
                key_enc: k.key_enc,
                key_hint: k.key_hint,
                priority: k.priority,
                weight: k.weight,
                max_concurrency: k.max_concurrency,
                status: k.status,
                status_reason: k.status_reason,
                status_code: k.status_code,
            })
            .collect();
        providers.push(ProviderBackup {
            name: p.name,
            provider_type: p.provider_type,
            base_url: p.base_url,
            formats: p.formats,
            protocol_mode: p.protocol_mode,
            key_strategy: p.key_strategy,
            model_map: p.model_map,
            models: p.models,
            model_allowlist: p.model_allowlist,
            balance_mode: p.balance_mode,
            balance_path: p.balance_path,
            balance_field: p.balance_field,
            balance_divisor: p.balance_divisor,
            recheck_mode: p.recheck_mode,
            recheck_hours: p.recheck_hours,
            test_model: p.test_model,
            parse_usage: p.parse_usage,
            supports_streaming: p.supports_streaming,
            timeout_ms: p.timeout_ms,
            stream_idle_timeout_ms: p.stream_idle_timeout_ms,
            max_concurrency: p.max_concurrency,
            cb_failure_threshold: p.cb_failure_threshold,
            cb_cooldown_s: p.cb_cooldown_s,
            extra_headers: p.extra_headers,
            enabled: p.enabled,
            keys,
        });
    }

    let mut route_name_by_id: HashMap<i64, String> = HashMap::new();
    let mut routes = Vec::with_capacity(cfg.routes.len());
    for r in &cfg.routes {
        route_name_by_id.insert(r.id, r.name.clone());
        let provider_names = r
            .provider_ids
            .iter()
            .filter_map(|pid| provider_name_by_id.get(pid).cloned())
            .collect();
        routes.push(RouteBackup {
            name: r.name.clone(),
            model_patterns: r.model_patterns.clone(),
            is_default: r.is_default,
            position: r.position,
            provider_names,
        });
    }

    let all_rules = sqlx::query("SELECT * FROM error_rules ORDER BY id")
        .fetch_all(pool)
        .await?;
    let error_rules = all_rules
        .iter()
        .map(parse_rule_row)
        .map(|r| ErrorRuleBackup {
            provider_name: r
                .provider_id
                .and_then(|pid| provider_name_by_id.get(&pid).cloned()),
            priority: r.priority,
            status_codes: r.status_codes,
            body_regex: r.body_regex,
            action: r.action,
            cooldown_s: r.cooldown_s,
            note: r.note,
            enabled: r.enabled,
            origin: r.origin,
        })
        .collect();

    let mut gks: Vec<GatewayKey> = cfg
        .gateway_keys
        .by_id
        .into_iter()
        .map(|(_, key)| key)
        .collect();
    gks.sort_by_key(|g| g.id);
    let gateway_keys = gks
        .into_iter()
        .map(|g| GatewayKeyBackup {
            name: g.name,
            key_hash: g.key_hash,
            key_prefix: g.key_prefix,
            route_name: g
                .route_id
                .and_then(|rid| route_name_by_id.get(&rid).cloned()),
            model_map: g
                .model_map
                .into_iter()
                .filter_map(|(pattern, target)| {
                    provider_name_by_id
                        .get(&target.provider_id)
                        .cloned()
                        .map(|provider_name| {
                            (
                                pattern,
                                GatewayModelTargetBackup {
                                    provider_name,
                                    model: target.model,
                                },
                            )
                        })
                })
                .collect(),
            rpm_limit: g.rpm_limit,
            max_concurrency: g.max_concurrency,
            spend_limit_nano_usd: g.spend_limit_nano_usd,
            spend_total_nano_usd: g.spend_total_nano_usd,
            enabled: g.enabled,
            disabled_reason: g.disabled_reason,
        })
        .collect();

    let settings_rows = sqlx::query("SELECT key, value FROM settings")
        .fetch_all(pool)
        .await?;
    let mut settings = BTreeMap::new();
    for r in settings_rows {
        let k: String = r.get("key");
        let v: String = r.get("value");
        settings.insert(k, v);
    }

    let price_rows = sqlx::query("SELECT * FROM model_prices ORDER BY model")
        .fetch_all(pool)
        .await?;
    let model_prices = price_rows.iter().map(parse_price_row).collect();
    let alias_rows = sqlx::query("SELECT upstream_model, priced_model FROM model_price_aliases")
        .fetch_all(pool)
        .await?;
    let model_price_aliases = alias_rows
        .iter()
        .map(|r| PriceAlias {
            upstream_model: r.get("upstream_model"),
            priced_model: r.get("priced_model"),
        })
        .collect();

    Ok(ConfigBackupBundle {
        version: 1,
        exported_at: now_ms(),
        providers,
        routes,
        error_rules,
        gateway_keys,
        settings,
        model_prices,
        model_price_aliases,
    })
}

/// Restore configuration atomically from a `ConfigBackupBundle`, preserving IDs for matching keys.
pub async fn restore_config_bundle(
    pool: &SqlitePool,
    bundle: &ConfigBackupBundle,
    allow_private_upstreams: bool,
) -> Result<()> {
    // Validate all URLs before touching DB
    for p in &bundle.providers {
        crate::security::validate_upstream_url(&p.base_url, allow_private_upstreams)
            .with_context(|| format!("invalid base_url for provider '{}'", p.name))?;
    }

    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    // In-flight requests refer to the local row id. New hashes use SQLite's
    // AUTOINCREMENT sequence and can never inherit a previously issued id.
    let existing_keys: HashMap<String, _> =
        sqlx::query("SELECT id, key_hash, spend_total_nano_usd, disabled_reason FROM gateway_keys")
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .map(|row| (row.get("key_hash"), row))
            .collect();
    sqlx::query("DELETE FROM route_providers")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM gateway_keys")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM error_rules")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM provider_keys")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM providers")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM routes").execute(&mut *tx).await?;
    sqlx::query("DELETE FROM model_price_aliases")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM model_prices")
        .execute(&mut *tx)
        .await?;

    let mut provider_ids: HashMap<String, i64> = HashMap::new();
    for p in &bundle.providers {
        let res = sqlx::query(
            "INSERT INTO providers (
                name, provider_type, base_url, formats, protocol_mode, key_strategy,
                model_map, models, model_allowlist, balance_mode, balance_path, balance_field,
                balance_divisor, recheck_mode, recheck_hours, test_model, parse_usage,
                supports_streaming, timeout_ms, stream_idle_timeout_ms, max_concurrency,
                cb_failure_threshold, cb_cooldown_s, extra_headers, enabled
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&p.name)
        .bind(&p.provider_type)
        .bind(&p.base_url)
        .bind(serde_json::to_string(&p.formats)?)
        .bind(p.protocol_mode.as_str())
        .bind(p.key_strategy.as_str())
        .bind(serde_json::to_string(&p.model_map)?)
        .bind(serde_json::to_string(&p.models)?)
        .bind(if p.model_allowlist { 1i64 } else { 0i64 })
        .bind(p.balance_mode.as_str())
        .bind(&p.balance_path)
        .bind(&p.balance_field)
        .bind(p.balance_divisor)
        .bind(p.recheck_mode.as_str())
        .bind(p.recheck_hours)
        .bind(&p.test_model)
        .bind(if p.parse_usage { 1i64 } else { 0i64 })
        .bind(if p.supports_streaming { 1i64 } else { 0i64 })
        .bind(p.timeout_ms)
        .bind(p.stream_idle_timeout_ms)
        .bind(p.max_concurrency)
        .bind(p.cb_failure_threshold)
        .bind(p.cb_cooldown_s)
        .bind(serde_json::to_string(&p.extra_headers)?)
        .bind(if p.enabled { 1i64 } else { 0i64 })
        .execute(&mut *tx)
        .await?;
        let pid = res.last_insert_rowid();
        provider_ids.insert(p.name.clone(), pid);

        for k in &p.keys {
            sqlx::query(
                "INSERT INTO provider_keys (
                    provider_id, alias, key_enc, key_hint, priority, weight, max_concurrency,
                    status, status_reason, status_code
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(pid)
            .bind(&k.alias)
            .bind(&k.key_enc)
            .bind(&k.key_hint)
            .bind(k.priority)
            .bind(k.weight.max(1))
            .bind(k.max_concurrency)
            .bind(k.status.as_str())
            .bind(&k.status_reason)
            .bind(k.status_code)
            .execute(&mut *tx)
            .await?;
        }
    }

    let mut route_ids: HashMap<String, i64> = HashMap::new();
    let mut has_default = false;
    for r in &bundle.routes {
        if r.is_default {
            has_default = true;
        }
        let res = sqlx::query(
            "INSERT INTO routes (name, model_patterns, is_default, position) VALUES (?, ?, ?, ?)",
        )
        .bind(&r.name)
        .bind(serde_json::to_string(&r.model_patterns)?)
        .bind(if r.is_default { 1i64 } else { 0i64 })
        .bind(r.position)
        .execute(&mut *tx)
        .await?;
        let rid = res.last_insert_rowid();
        route_ids.insert(r.name.clone(), rid);

        for (pos, pname) in r.provider_names.iter().enumerate() {
            if let Some(&pid) = provider_ids.get(pname) {
                sqlx::query(
                    "INSERT OR IGNORE INTO route_providers (route_id, provider_id, position) VALUES (?, ?, ?)",
                )
                .bind(rid)
                .bind(pid)
                .bind(pos as i64)
                .execute(&mut *tx)
                .await?;
            }
        }
    }
    if !has_default {
        sqlx::query("INSERT INTO routes (name, model_patterns, is_default, position) VALUES ('default', '[]', 1, 1000)")
            .execute(&mut *tx)
            .await?;
    }

    for er in &bundle.error_rules {
        let pid = er
            .provider_name
            .as_ref()
            .and_then(|n| provider_ids.get(n).copied());
        sqlx::query(
            "INSERT INTO error_rules (provider_id, priority, status_codes, body_regex, action, cooldown_s, note, enabled, origin)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(pid)
        .bind(er.priority)
        .bind(&er.status_codes)
        .bind(&er.body_regex)
        .bind(er.action.as_str())
        .bind(None::<i64>)
        .bind(&er.note)
        .bind(if er.enabled { 1i64 } else { 0i64 })
        .bind(er.origin.as_str())
        .execute(&mut *tx)
        .await?;
    }

    for gk in &bundle.gateway_keys {
        let existing = existing_keys.get(&gk.key_hash);
        let gateway_key_id = existing.map(|row| row.get::<i64, _>("id"));
        let rid = gk
            .route_name
            .as_ref()
            .and_then(|n| route_ids.get(n).copied());
        let model_map: BTreeMap<String, GatewayModelTarget> = gk
            .model_map
            .iter()
            .filter_map(|(pattern, target)| {
                provider_ids
                    .get(&target.provider_name)
                    .copied()
                    .map(|provider_id| {
                        (
                            pattern.clone(),
                            GatewayModelTarget {
                                provider_id,
                                model: target.model.clone(),
                            },
                        )
                    })
            })
            .collect();
        // An older backup must not erase newer charges or acknowledge unknown spend.
        let previous_total = existing.map_or(0, |row| row.get::<i64, _>("spend_total_nano_usd"));
        let previous_reason =
            existing.and_then(|row| row.get::<Option<String>, _>("disabled_reason"));
        let spend_total_nano_usd = gk.spend_total_nano_usd.max(previous_total);
        let reason = gk.disabled_reason.as_deref();
        let disabled_reason = gateway_key_disabled_reason(
            previous_reason.as_deref() == Some("manual")
                || reason == Some("manual")
                || (!gk.enabled && !matches!(reason, Some("unknown_cost" | "spend_limit"))),
            previous_reason.as_deref() == Some("unknown_cost") || reason == Some("unknown_cost"),
            gk.spend_limit_nano_usd,
            spend_total_nano_usd,
        );
        sqlx::query(
            "INSERT INTO gateway_keys (
                id, name, key_hash, key_prefix, route_id, model_map, rpm_limit, max_concurrency,
                spend_limit_nano_usd, spend_total_nano_usd, enabled, disabled_reason
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(gateway_key_id)
        .bind(&gk.name)
        .bind(&gk.key_hash)
        .bind(&gk.key_prefix)
        .bind(rid)
        .bind(serde_json::to_string(&model_map)?)
        .bind(gk.rpm_limit)
        .bind(gk.max_concurrency)
        .bind(gk.spend_limit_nano_usd)
        .bind(spend_total_nano_usd)
        .bind(disabled_reason.is_none())
        .bind(disabled_reason)
        .execute(&mut *tx)
        .await?;
    }

    for (k, v) in &bundle.settings {
        sqlx::query(
            "INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )
        .bind(k)
        .bind(v)
        .execute(&mut *tx)
        .await?;
    }

    for mp in &bundle.model_prices {
        sqlx::query(
            "INSERT INTO model_prices (model, catalog_base, override_base, catalog_tier, override_tier, catalog_imported)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&mp.model)
        .bind(serde_json::to_string(&mp.catalog_base)?)
        .bind(serde_json::to_string(&mp.override_base)?)
        .bind(serde_json::to_string(&mp.catalog_tier)?)
        .bind(serde_json::to_string(&mp.override_tier)?)
        .bind(if mp.catalog_imported { 1i64 } else { 0i64 })
        .execute(&mut *tx)
        .await?;
    }

    for al in &bundle.model_price_aliases {
        sqlx::query(
            "INSERT OR IGNORE INTO model_price_aliases (upstream_model, priced_model) VALUES (?, ?)",
        )
        .bind(&al.upstream_model)
        .bind(&al.priced_model)
        .execute(&mut *tx)
        .await?;
    }

    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    Ok(())
}

/// Import configuration directly from a legacy Cloudflare D1 SQLite database file
/// (created by `wrangler d1 export` imported into SQLite or `.wrangler/state/v3/d1/.../*.sqlite`),
/// optionally re-encrypting provider keys from `legacy_encryption_key` to `target_encryption_key`.
pub async fn import_from_legacy_sqlite(
    target_pool: &SqlitePool,
    legacy_db_path: &Path,
    legacy_encryption_key: Option<&str>,
    target_encryption_key: &str,
    allow_private_upstreams: bool,
) -> Result<(usize, usize, usize)> {
    let url = format!("sqlite://{}?mode=ro", legacy_db_path.display());
    let src_pool = SqlitePoolOptions::new()
        .max_connections(2)
        .connect(&url)
        .await
        .with_context(|| {
            format!(
                "failed to open legacy SQLite database {}",
                legacy_db_path.display()
            )
        })?;

    let src_providers = sqlx::query("SELECT * FROM providers ORDER BY id")
        .fetch_all(&src_pool)
        .await?;
    let src_keys = sqlx::query("SELECT * FROM provider_keys ORDER BY provider_id, priority, id")
        .fetch_all(&src_pool)
        .await?;
    let src_routes = sqlx::query("SELECT * FROM routes ORDER BY position, id")
        .fetch_all(&src_pool)
        .await?;
    let src_rp = sqlx::query(
        "SELECT route_id, provider_id FROM route_providers ORDER BY route_id, position",
    )
    .fetch_all(&src_pool)
    .await?;
    let src_rules = sqlx::query("SELECT * FROM error_rules ORDER BY id")
        .fetch_all(&src_pool)
        .await?;
    let src_gks = sqlx::query("SELECT * FROM gateway_keys ORDER BY id")
        .fetch_all(&src_pool)
        .await?;
    let src_settings = sqlx::query("SELECT key, value FROM settings")
        .fetch_all(&src_pool)
        .await?;

    let mut keys_by_pid: HashMap<i64, Vec<ProviderKeyBackup>> = HashMap::new();
    let mut total_keys = 0usize;
    for r in src_keys {
        let pid: i64 = r.get("provider_id");
        let raw_enc: String = r.get("key_enc");
        let final_enc = if let Some(old_secret) = legacy_encryption_key {
            let plain = crate::crypto::decrypt_secret(&raw_enc, old_secret)?;
            crate::crypto::encrypt_secret(plain.as_str(), target_encryption_key)?
        } else {
            raw_enc
        };
        let status_s: String = r.get("status");
        let status_code: Option<i64> = r.try_get("status_code").ok().flatten();
        keys_by_pid.entry(pid).or_default().push(ProviderKeyBackup {
            alias: r.get("alias"),
            key_enc: final_enc,
            key_hint: r.get("key_hint"),
            priority: r.get("priority"),
            weight: 1,
            max_concurrency: None,
            status: KeyStatus::parse(&status_s),
            status_reason: r.get("status_reason"),
            status_code,
        });
        total_keys += 1;
    }

    let mut pname_by_id: HashMap<i64, String> = HashMap::new();
    let mut providers = Vec::with_capacity(src_providers.len());
    for r in src_providers {
        let id: i64 = r.get("id");
        let name: String = r.get("name");
        pname_by_id.insert(id, name.clone());
        let formats: Vec<WireFormat> =
            serde_json::from_str(&r.get::<String, _>("formats")).unwrap_or_default();
        let ks: String = r.get("key_strategy");
        let bm: String = r.get("balance_mode");
        let rm: String = r.get("recheck_mode");
        providers.push(ProviderBackup {
            name,
            provider_type: "relay".to_string(),
            base_url: r.get("base_url"),
            formats,
            protocol_mode: ProtocolMode::Passthrough,
            key_strategy: KeyStrategy::parse(&ks).unwrap_or(KeyStrategy::Sequential),
            model_map: serde_json::from_str(&r.get::<String, _>("model_map")).unwrap_or_default(),
            models: serde_json::from_str(&r.get::<String, _>("models")).unwrap_or_default(),
            model_allowlist: r.get::<i64, _>("model_allowlist") == 1,
            balance_mode: BalanceMode::parse(&bm).unwrap_or(BalanceMode::Standard),
            balance_path: r.get("balance_path"),
            balance_field: r.get("balance_field"),
            balance_divisor: r.get("balance_divisor"),
            recheck_mode: RecheckMode::parse(&rm).unwrap_or(RecheckMode::Auto),
            recheck_hours: r.get("recheck_hours"),
            test_model: r.get("test_model"),
            parse_usage: r.get::<i64, _>("parse_usage") == 1,
            supports_streaming: true,
            timeout_ms: r.get("timeout_ms"),
            stream_idle_timeout_ms: 90_000,
            max_concurrency: 0,
            cb_failure_threshold: 0,
            cb_cooldown_s: 60,
            extra_headers: serde_json::from_str(&r.get::<String, _>("extra_headers"))
                .unwrap_or_default(),
            enabled: r.get::<i64, _>("enabled") == 1,
            keys: keys_by_pid.remove(&id).unwrap_or_default(),
        });
    }

    let mut rp_map: HashMap<i64, Vec<String>> = HashMap::new();
    for r in src_rp {
        let rid: i64 = r.get("route_id");
        let pid: i64 = r.get("provider_id");
        if let Some(name) = pname_by_id.get(&pid) {
            rp_map.entry(rid).or_default().push(name.clone());
        }
    }

    let mut rname_by_id: HashMap<i64, String> = HashMap::new();
    let mut routes = Vec::with_capacity(src_routes.len());
    for r in src_routes {
        let id: i64 = r.get("id");
        let name: String = r.get("name");
        rname_by_id.insert(id, name.clone());
        routes.push(RouteBackup {
            name,
            model_patterns: serde_json::from_str(&r.get::<String, _>("model_patterns"))
                .unwrap_or_default(),
            is_default: r.get::<i64, _>("is_default") == 1,
            position: r.get("position"),
            provider_names: rp_map.remove(&id).unwrap_or_default(),
        });
    }

    let error_rules: Vec<ErrorRuleBackup> = src_rules
        .iter()
        .map(|r| {
            let pid: Option<i64> = r.get("provider_id");
            let action_s: String = r.get("action");
            let origin_s: String = r.try_get("origin").unwrap_or_else(|_| "rule".to_string());
            ErrorRuleBackup {
                provider_name: pid.and_then(|id| pname_by_id.get(&id).cloned()),
                priority: r.get("priority"),
                status_codes: r.get("status_codes"),
                body_regex: r.get("body_regex"),
                action: ErrorAction::parse(&action_s).unwrap_or(ErrorAction::UpstreamError),
                cooldown_s: r.get("cooldown_s"),
                note: r.get("note"),
                enabled: r.get::<i64, _>("enabled") == 1,
                origin: RuleOrigin::parse(&origin_s),
            }
        })
        .collect();

    let gateway_keys: Vec<GatewayKeyBackup> = src_gks
        .iter()
        .map(|r| {
            let rid: Option<i64> = r.get("route_id");
            GatewayKeyBackup {
                name: r.get("name"),
                key_hash: r.get("key_hash"),
                key_prefix: r.get("key_prefix"),
                route_name: rid.and_then(|id| rname_by_id.get(&id).cloned()),
                model_map: BTreeMap::new(),
                rpm_limit: None,
                max_concurrency: None,
                spend_limit_nano_usd: None,
                spend_total_nano_usd: 0,
                enabled: r.get::<i64, _>("enabled") == 1,
                disabled_reason: if r.get::<i64, _>("enabled") == 1 {
                    None
                } else {
                    Some("manual".to_string())
                },
            }
        })
        .collect();

    let mut settings = BTreeMap::new();
    for r in src_settings {
        settings.insert(r.get("key"), r.get("value"));
    }

    let model_prices: Vec<PriceRecord> = sqlx::query("SELECT * FROM model_prices")
        .fetch_all(&src_pool)
        .await
        .map(|rows| rows.iter().map(parse_price_row).collect())
        .unwrap_or_default();
    let model_price_aliases: Vec<PriceAlias> =
        sqlx::query("SELECT upstream_model, priced_model FROM model_price_aliases")
            .fetch_all(&src_pool)
            .await
            .map(|rows| {
                rows.iter()
                    .map(|r| PriceAlias {
                        upstream_model: r.get("upstream_model"),
                        priced_model: r.get("priced_model"),
                    })
                    .collect()
            })
            .unwrap_or_default();

    let prov_count = providers.len();
    let route_count = routes.len();

    let bundle = ConfigBackupBundle {
        version: 1,
        exported_at: now_ms(),
        providers,
        routes,
        error_rules,
        gateway_keys,
        settings,
        model_prices,
        model_price_aliases,
    };

    restore_config_bundle(target_pool, &bundle, allow_private_upstreams).await?;
    Ok((prov_count, total_keys, route_count))
}
