pub mod models;
use crate::domain::pricing::{build_price_index, PriceAlias, PriceIndex, PriceRecord};
use anyhow::{bail, Context, Result};
use dashmap::DashMap;
use models::*;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteRow, SqliteSynchronous};
use sqlx::{Row, SqlitePool};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;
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
// In-memory routing and pricing snapshot with per-key spend state.
fields! { #[derive(Debug, Clone, Default)] ConfigSnapshot {
    version: i64, providers: HashMap<i64, Provider>, keys_by_provider: HashMap<i64, Vec<ProviderKey>>, routes: Vec<Route>, rules: Vec<ErrorRule>,
    gateway_keys: GatewayKeyIndex, settings: Settings, prices: PriceIndex,
}}
/// Initialize the SQLite WAL connection pool and apply embedded migrations.
pub async fn init_pool(database_path: &Path, max_connections: u32) -> Result<SqlitePool> {
    if let Some(parent) = database_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).with_context(|| format!("failed to create database directory {}", parent.display()))?;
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
        .with_context(|| format!("failed to open SQLite database at {}", database_path.display()))?;
    run_migrations(&pool).await?;
    Ok(pool)
}
pub async fn run_migrations(pool: &SqlitePool) -> Result<()> {
    sqlx::migrate!("./migrations").run(pool).await.context("failed to apply SQLite migrations")?;
    Ok(())
}
const PROVIDERS: &str = "SELECT * FROM providers ORDER BY id";
const KEYS: &str = "SELECT * FROM provider_keys ORDER BY provider_id, priority, id";
const GATEWAY_KEYS: &str = "SELECT * FROM gateway_keys ORDER BY id";
const SETTINGS: &str = "SELECT key, value FROM settings";
const ALIASES: &str = "SELECT upstream_model, priced_model FROM model_price_aliases";
async fn rows(pool: &SqlitePool, sql: &str) -> sqlx::Result<Vec<SqliteRow>> {
    sqlx::query(sql).fetch_all(pool).await
}
fn json_column<T: serde::de::DeserializeOwned + Default>(row: &SqliteRow, column: &str) -> T {
    serde_json::from_str(row.get(column)).unwrap_or_default()
}
async fn load_routes(pool: &SqlitePool) -> Result<Vec<Route>> {
    let routes = rows(pool, "SELECT * FROM routes ORDER BY position, id").await?;
    let mut chains: HashMap<i64, Vec<i64>> = HashMap::new();
    let links = "SELECT route_id, provider_id FROM route_providers ORDER BY route_id, position";
    for (route, provider) in sqlx::query_as(links).fetch_all(pool).await? {
        chains.entry(route).or_default().push(provider);
    }
    Ok(routes
        .iter()
        .map(|r| {
            let id = r.get("id");
            Route {
                id,
                name: r.get("name"),
                model_patterns: json_column(r, "model_patterns"),
                is_default: r.get::<i64, _>("is_default") == 1,
                position: r.get("position"),
                provider_ids: chains.remove(&id).unwrap_or_default(),
            }
        })
        .collect())
}

/// Load the full configuration snapshot from SQLite.
pub async fn load_config(pool: &SqlitePool) -> Result<ConfigSnapshot> {
    let providers = rows(pool, PROVIDERS).await?.iter().map(parse_provider_row).map(|p| (p.id, p)).collect();
    let mut keys_by_provider: HashMap<i64, Vec<ProviderKey>> = HashMap::new();
    for key in rows(pool, KEYS).await?.iter().map(parse_key_row) {
        keys_by_provider.entry(key.provider_id).or_default().push(key);
    }
    let routes = load_routes(pool).await?;
    let active_rules = "SELECT * FROM error_rules WHERE enabled = 1 ORDER BY (provider_id IS NULL), priority, id";
    let rules = rows(pool, active_rules).await?.iter().map(parse_rule_row).collect();
    let gateway_keys = rows(pool, GATEWAY_KEYS).await?.iter().map(parse_gateway_key_row).collect();
    let settings = parse_settings_rows(&rows(pool, SETTINGS).await?);
    let prices: Vec<_> = rows(pool, "SELECT * FROM model_prices").await?.iter().map(parse_price_row).collect();
    let aliases = sqlx::query_as(ALIASES).fetch_all(pool).await?;
    Ok(ConfigSnapshot { version: settings.config_version, providers, keys_by_provider, routes, rules, gateway_keys, settings, prices: build_price_index(&prices, &aliases) })
}

pub fn parse_provider_row(r: &SqliteRow) -> Provider {
    let divisor: f64 = r.get("balance_divisor");
    row! { r => Provider {
        id, name, provider_type, base_url, models_fetched_at, balance_path, balance_field, recheck_hours, test_model,
        timeout_ms, stream_idle_timeout_ms, max_concurrency, cb_failure_threshold, cb_cooldown_s, health_status,
        last_health_check_at, last_health_error, created_at,
    } with {
        formats: json_column(r, "formats"),
        protocol_mode: ProtocolMode::parse(r.get("protocol_mode")).unwrap_or(ProtocolMode::Passthrough),
        key_strategy: KeyStrategy::parse(r.get("key_strategy")).unwrap_or(KeyStrategy::Sequential),
        model_map: json_column(r, "model_map"), models: json_column(r, "models"),
        model_allowlist: r.get::<i64, _>("model_allowlist") == 1,
        balance_mode: BalanceMode::parse(r.get("balance_mode")).unwrap_or(BalanceMode::Standard),
        balance_divisor: if divisor.is_finite() && divisor > 0.0 { divisor } else { 1.0 },
        recheck_mode: RecheckMode::parse(r.get("recheck_mode")).unwrap_or(RecheckMode::Auto),
        parse_usage: r.get::<i64, _>("parse_usage") == 1, supports_streaming: r.get::<i64, _>("supports_streaming") == 1,
        extra_headers: json_column(r, "extra_headers"), enabled: r.get::<i64, _>("enabled") == 1,
    } }
}

pub fn parse_key_row(r: &SqliteRow) -> ProviderKey {
    row! { r => ProviderKey {
        id, provider_id, alias, key_enc, key_version, key_hint, priority, max_concurrency, status_reason, status_code,
        status_changed_at, cooldown_until, next_recheck_at, balance, balance_checked_at, created_at,
    } with {
        weight: r.get::<i64, _>("weight").max(1), status: KeyStatus::parse(r.get("status")),
    } }
}
pub fn parse_rule_row(r: &SqliteRow) -> ErrorRule {
    row! { r => ErrorRule {
        id, provider_id, priority, status_codes, body_regex, cooldown_s, note,
    } with {
        action: ErrorAction::parse(r.get("action")).unwrap_or(ErrorAction::UpstreamError),
        enabled: r.get::<i64, _>("enabled") == 1, origin: RuleOrigin::parse(r.get("origin")),
    } }
}
pub fn parse_gateway_key_row(r: &SqliteRow) -> GatewayKey {
    row! { r => GatewayKey {
        id, name, key_hash, key_prefix, route_id, rpm_limit, max_concurrency, spend_limit_nano_usd, spend_total_nano_usd,
        disabled_reason, last_used_at, created_at,
    } with {
        model_map: json_column(r, "model_map"), enabled: r.get::<i64, _>("enabled") == 1,
    } }
}
pub fn parse_settings_rows(rows: &[SqliteRow]) -> Settings {
    let mut settings = Settings::default();
    for row in rows {
        let value: &str = row.get("value");
        macro_rules! parse_numeric {
            ($($field:ident),+) => {
                match row.get::<&str, _>("key") {
                    $(stringify!($field) => settings.$field = value.parse().unwrap_or(settings.$field),)+
                    "keep_retrying_pending_requests" => {
                        settings.keep_retrying_pending_requests = matches!(
                            value.trim().to_ascii_lowercase().as_str(), "true" | "1"
                        );
                    }
                    _ => {}
                }
            };
        }
        parse_numeric!(
            log_retention_days,
            max_attempts,
            balance_refresh_hours,
            model_refresh_hours,
            health_check_interval_s,
            request_timeout_ms,
            stream_idle_timeout_ms,
            retry_budget_percent,
            retry_base_backoff_ms,
            config_version
        );
    }
    settings
}

pub fn parse_price_row(r: &SqliteRow) -> PriceRecord {
    row! { r => PriceRecord {
        model,
    } with {
        catalog_imported: r.get::<i64, _>("catalog_imported") == 1, catalog_base: json_column(r, "catalog_base"),
        override_base: json_column(r, "override_base"), catalog_tier: json_column(r, "catalog_tier"),
        override_tier: json_column(r, "override_tier"),
    } }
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
pub async fn persist_key_patch(pool: &SqlitePool, key_id: i64, patch: &KeyStatePatch, now: i64, force: bool) -> Result<bool> {
    let mut tx = pool.begin().await?;
    let res = execute!(&mut *tx, "UPDATE provider_keys
            SET status = ?, status_reason = ?, status_code = ?, cooldown_until = ?, next_recheck_at = ?, status_changed_at = ?
          WHERE id = ? AND (? OR status NOT IN ('invalid', 'disabled'))";
        patch.status.as_str(), &patch.status_reason, patch.status_code, patch.cooldown_until, patch.next_recheck_at, now,
        key_id, force
    )
    .await?;
    let changed = res.rows_affected() > 0;
    if changed {
        bump_config_version(&mut tx).await?;
    }
    tx.commit().await?;
    Ok(changed)
}

/// Insert a batch of request log entries in a single transaction.
pub async fn insert_request_logs_batch(pool: &SqlitePool, entries: &[RequestLogEntry]) -> Result<Vec<GatewayKeySpendUpdate>> {
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let mut tx = pool.begin().await?;
    let mut spend_updates = Vec::with_capacity(entries.len());
    for e in entries {
        let attempts_json = serde_json::to_string(&e.attempts).unwrap_or_else(|_| "[]".to_string());
        let err_truncated = e.error.as_deref().map(|s| s.chars().take(500).collect::<String>());
        execute!(&mut *tx, "INSERT INTO request_logs (
                ts, request_id, gateway_key_id, route_id, format, path, model, upstream_model,
                provider_id, key_id, status, stream, latency_ms, gateway_overhead_ms,
                upstream_ttfb_ms, ttfb_ms, input_tokens, output_tokens, cache_tokens,
                cache_write_tokens, cost_nano_usd, cost_reason, priced_model, price_match_type,
                price_tier_threshold_tokens, cache_read_savings_nano_usd, failovers, attempts, error
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)";
            e.ts, &e.request_id, e.gateway_key_id, e.route_id, &e.format, &e.path, &e.model, &e.upstream_model,
            e.provider_id, e.key_id, e.status as i64, e.stream, e.latency_ms, e.gateway_overhead_ms, e.upstream_ttfb_ms,
            e.ttfb_ms, e.input_tokens, e.output_tokens, e.cache_tokens, e.cache_write_tokens, e.cost_nano_usd,
            &e.cost_reason, &e.priced_model, &e.price_match_type, e.price_tier_threshold_tokens,
            e.cache_read_savings_nano_usd, e.failovers, attempts_json, err_truncated
        )
        .await?;
        if let Some(gk_id) = e.gateway_key_id {
            if !e.upstream_completed {
                sqlx::query("UPDATE gateway_keys SET last_used_at = ? WHERE id = ?").bind(e.ts).bind(gk_id).execute(&mut *tx).await?;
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
                let total = row.get::<i64, _>("spend_total_nano_usd").saturating_add(e.cost_nano_usd.unwrap_or_default().max(0));
                let disabled_reason = gateway_key_disabled_reason(
                    current_reason.as_deref() == Some("manual") || (current_reason.is_none() && row.get::<i64, _>("enabled") == 0),
                    current_reason.as_deref() == Some("unknown_cost") || e.unknown_upstream_cost,
                    row.get("spend_limit_nano_usd"),
                    total,
                );
                execute!(&mut *tx, "UPDATE gateway_keys
                     SET last_used_at = ?, spend_total_nano_usd = ?, enabled = ?, disabled_reason = ?
                     WHERE id = ?";
                    e.ts, total, disabled_reason.is_none(), disabled_reason, gk_id
                )
                .await?;
                spend_updates.push(GatewayKeySpendUpdate { gateway_key_id: gk_id, spend_total_nano_usd: total, disabled_reason });
            }
        }
    }
    tx.commit().await?;
    Ok(spend_updates)
}

/// Persist a fail-closed gateway-key state when completed request accounting could not be recorded.
pub async fn lock_gateway_key_for_unknown_cost(pool: &SqlitePool, gateway_key_id: i64) -> Result<()> {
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
pub async fn record_audit(pool: &SqlitePool, ip: Option<&str>, action: &str, target_type: Option<&str>, target_id: Option<&str>, summary: &str, status: &str) {
    let res = execute!(pool, "INSERT INTO audit_logs (ts, actor, ip_address, action, target_type, target_id, summary, status)
         VALUES (?, 'admin', ?, ?, ?, ?, ?, ?)";
        now_ms(), ip, action, target_type, target_id, summary.chars().take(500).collect::<String>(), status
    )
    .await;
    if let Err(err) = res {
        tracing::warn!(error = %err, action, "failed to write audit log");
    }
}
/// Create a server-side admin session row.
pub async fn create_admin_session(pool: &SqlitePool, token_hash: &str, csrf_token: &str, ttl_secs: u64, ip: Option<&str>, user_agent: Option<&str>) -> Result<()> {
    let now = now_ms();
    let expires_at = now + (ttl_secs as i64) * 1000;
    execute!(pool, "INSERT INTO admin_sessions (token_hash, csrf_token, created_at, expires_at, last_seen_at, ip_address, user_agent)
         VALUES (?, ?, ?, ?, ?, ?, ?)";
        token_hash, csrf_token, now, expires_at, now, ip, user_agent.map(|s| s.chars().take(200).collect::<String>())
    )
    .await?;
    Ok(())
}

pub async fn get_admin_session(pool: &SqlitePool, token_hash: &str) -> Result<Option<AdminSession>> {
    let session = sqlx::query_as::<_, AdminSession>("SELECT * FROM admin_sessions WHERE token_hash = ?").bind(token_hash).fetch_optional(pool).await?;
    if session.as_ref().is_some_and(|s| s.expires_at <= now_ms()) {
        let _ = delete_admin_session(pool, token_hash).await;
        return Ok(None);
    }
    Ok(session)
}
pub async fn delete_admin_session(pool: &SqlitePool, token_hash: &str) -> Result<()> {
    sqlx::query("DELETE FROM admin_sessions WHERE token_hash = ?").bind(token_hash).execute(pool).await?;
    Ok(())
}
pub async fn purge_expired_sessions(pool: &SqlitePool) -> Result<u64> {
    let res = sqlx::query("DELETE FROM admin_sessions WHERE expires_at <= ?").bind(now_ms()).execute(pool).await?;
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
    let retention_days: i64 = sqlx::query_scalar("SELECT value FROM settings WHERE key = 'log_retention_days'")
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
    let path_str = dest.to_str().ok_or_else(|| anyhow::anyhow!("backup destination path is not valid UTF-8"))?;
    // VACUUM INTO takes a string literal; single-quote escape safely.
    let escaped = path_str.replace('\'', "''");
    sqlx::query(&format!("VACUUM INTO '{escaped}'")).execute(pool).await.context("SQLite VACUUM INTO backup failed")?;
    Ok(())
}

/// Re-encrypt all stored provider API keys from `old_secret` to `new_secret` atomically.
pub async fn rotate_encryption_key(pool: &SqlitePool, old_secret: &str, new_secret: &str) -> Result<usize> {
    if new_secret.len() < 16 {
        bail!("new encryption key must be at least 16 characters");
    }
    let rows = sqlx::query("SELECT id, key_enc, key_version FROM provider_keys ORDER BY id").fetch_all(pool).await?;
    let mut tx = pool.begin().await?;
    let mut count = 0usize;
    for r in rows {
        let id: i64 = r.get("id");
        let enc: String = r.get("key_enc");
        let ver: i64 = r.get("key_version");
        let plain = crate::crypto::decrypt_secret(&enc, old_secret).with_context(|| format!("failed to decrypt provider_key id={id} with old key"))?;
        let re_enc = crate::crypto::encrypt_secret(plain.as_str(), new_secret)?;
        execute!(&mut *tx, "UPDATE provider_keys SET key_enc = ?, key_version = ? WHERE id = ?"; re_enc, ver + 1, id).await?;
        count += 1;
    }
    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    Ok(count)
}

// Per-field serde defaults keep missing required fields distinct from older optional fields.
macro_rules! backup_defaults {
    ($($name:ident: $ty:ty = $value:expr),+ $(,)?) => { $(fn $name() -> $ty { $value })+ };
}
backup_defaults! {
    default_provider_type: String = "relay".to_string(), default_protocol_mode: ProtocolMode = ProtocolMode::Passthrough,
    default_balance_mode: BalanceMode = BalanceMode::Standard, default_recheck_mode: RecheckMode = RecheckMode::Auto,
    default_one: f64 = 1.0, default_recheck_hours: f64 = 6.0, default_true: bool = true, default_timeout_ms: i64 = 60_000,
    default_idle_timeout_ms: i64 = 90_000, default_cb_cooldown: i64 = 60, default_weight: i64 = 1,
    default_key_status: KeyStatus = KeyStatus::Active, default_rule_prio: i64 = 100, default_origin: RuleOrigin = RuleOrigin::Rule,
}
// Serializable full configuration bundle for JSON backup/restore & legacy D1 migration.
record! { ConfigBackupBundle {
    version: u32, exported_at: i64, providers: Vec<ProviderBackup>, routes: Vec<RouteBackup>,
    error_rules: Vec<ErrorRuleBackup>, gateway_keys: Vec<GatewayKeyBackup>, settings: BTreeMap<String, String>,
    #[serde(default)] model_prices: Vec<PriceRecord>, #[serde(default)] model_price_aliases: Vec<PriceAlias>,
}}
record! { ProviderBackup {
    name: String, #[serde(default = "default_provider_type")] provider_type: String, base_url: String,
    formats: Vec<WireFormat>, #[serde(default = "default_protocol_mode")] protocol_mode: ProtocolMode,
    key_strategy: KeyStrategy, #[serde(default)] model_map: BTreeMap<String, String>, #[serde(default)] models: Vec<String>,
    #[serde(default)] model_allowlist: bool, #[serde(default = "default_balance_mode")] balance_mode: BalanceMode,
    balance_path: Option<String>, balance_field: Option<String>, #[serde(default = "default_one")] balance_divisor: f64,
    #[serde(default = "default_recheck_mode")] recheck_mode: RecheckMode,
    #[serde(default = "default_recheck_hours")] recheck_hours: f64, test_model: Option<String>,
    #[serde(default = "default_true")] parse_usage: bool, #[serde(default = "default_true")] supports_streaming: bool,
    #[serde(default = "default_timeout_ms")] timeout_ms: i64,
    #[serde(default = "default_idle_timeout_ms")] stream_idle_timeout_ms: i64, #[serde(default)] max_concurrency: i64,
    #[serde(default)] cb_failure_threshold: i64,
    #[serde(default = "default_cb_cooldown")] cb_cooldown_s: i64, #[serde(default)] extra_headers: BTreeMap<String, String>,
    #[serde(default = "default_true")] enabled: bool, #[serde(default)] keys: Vec<ProviderKeyBackup>,
}}

record! { ProviderKeyBackup {
    #[serde(default)] alias: String, key_enc: String, #[serde(default)] key_hint: String, #[serde(default)] priority: i64,
    #[serde(default = "default_weight")] weight: i64, max_concurrency: Option<i64>,
    #[serde(default = "default_key_status")] status: KeyStatus, status_reason: Option<String>, status_code: Option<i64>,
}}
record! { RouteBackup {
    name: String, #[serde(default)] model_patterns: Vec<String>, #[serde(default)] is_default: bool,
    #[serde(default)] position: i64, #[serde(default)] provider_names: Vec<String>,
}}
record! { ErrorRuleBackup {
    provider_name: Option<String>, #[serde(default = "default_rule_prio")] priority: i64,
    #[serde(default)] status_codes: String, body_regex: Option<String>, action: ErrorAction, cooldown_s: Option<i64>,
    note: Option<String>, #[serde(default = "default_true")] enabled: bool,
    #[serde(default = "default_origin")] origin: RuleOrigin,
}}
record! { GatewayKeyBackup {
    name: String, key_hash: String, key_prefix: String, route_name: Option<String>,
    #[serde(default)] model_map: BTreeMap<String, GatewayModelTargetBackup>, rpm_limit: Option<i64>,
    max_concurrency: Option<i64>,
    #[serde(default, with = "models::option_i64_as_string")] spend_limit_nano_usd: Option<i64>,
    #[serde(default, with = "models::i64_as_string")] spend_total_nano_usd: i64,
    #[serde(default = "default_true")] enabled: bool, #[serde(default)] disabled_reason: Option<String>,
}}
record! { GatewayModelTargetBackup { provider_name: String, model: String, }}
/// Export configuration (with encrypted keys intact — never plaintext secrets).
pub async fn export_config_bundle(pool: &SqlitePool) -> Result<ConfigBackupBundle> {
    Ok(read_bundle(pool, None).await?.0)
}
struct LegacyKeys<'a> {
    old: Option<&'a str>,
    new: &'a str,
}
/// D1 databases predate the streaming, circuit and spend fields. Keep their original import defaults, including when importing a newer schema as D1.
async fn read_bundle(pool: &SqlitePool, legacy: Option<LegacyKeys<'_>>) -> Result<(ConfigBackupBundle, usize)> {
    let provider_rows = rows(pool, PROVIDERS).await?;
    let keys = rows(pool, KEYS).await?;
    let total_keys = keys.len();
    let mut by_provider: HashMap<i64, Vec<ProviderKeyBackup>> = HashMap::new();
    for r in keys {
        let mut key_enc = r.get::<String, _>("key_enc");
        if let Some(LegacyKeys { old: Some(old), new }) = &legacy {
            let plain = crate::crypto::decrypt_secret(&key_enc, old)?;
            key_enc = crate::crypto::encrypt_secret(plain.as_str(), new)?;
        }
        let (weight, max_concurrency) = match legacy {
            Some(_) => (1, None),
            None => (r.get::<i64, _>("weight").max(1), r.get("max_concurrency")),
        };
        by_provider.entry(r.get("provider_id")).or_default().push(row! { r => ProviderKeyBackup { alias, key_hint, priority, status_reason } with {
            key_enc, weight, max_concurrency, status: KeyStatus::parse(r.get("status")), status_code: r.try_get("status_code").ok().flatten(),
        } });
    }
    let mut providers = Vec::with_capacity(provider_rows.len());
    let mut names = HashMap::<i64, String>::new();
    let d1 = legacy.is_some();
    for r in &provider_rows {
        let id = r.get("id");
        let name: String = r.get("name");
        names.insert(id, name.clone());
        let divisor: f64 = r.get("balance_divisor");
        providers.push(row! { r => ProviderBackup { base_url, balance_path, balance_field, recheck_hours, test_model, timeout_ms } with {
            name, provider_type: if d1 { default_provider_type() } else { r.get("provider_type") }, formats: json_column(r, "formats"),
            protocol_mode: if d1 { ProtocolMode::Passthrough } else { ProtocolMode::parse(r.get("protocol_mode")).unwrap_or(ProtocolMode::Passthrough) },
            key_strategy: KeyStrategy::parse(r.get("key_strategy")).unwrap_or(KeyStrategy::Sequential), model_map: json_column(r, "model_map"),
            models: json_column(r, "models"), model_allowlist: r.get::<i64, _>("model_allowlist") == 1,
            balance_mode: BalanceMode::parse(r.get("balance_mode")).unwrap_or(BalanceMode::Standard),
            balance_divisor: if d1 || (divisor.is_finite() && divisor > 0.0) { divisor } else { 1.0 },
            recheck_mode: RecheckMode::parse(r.get("recheck_mode")).unwrap_or(RecheckMode::Auto),
            parse_usage: r.get::<i64, _>("parse_usage") == 1, supports_streaming: d1 || r.get::<i64, _>("supports_streaming") == 1,
            stream_idle_timeout_ms: if d1 { 90_000 } else { r.get("stream_idle_timeout_ms") },
            max_concurrency: if d1 { 0 } else { r.get("max_concurrency") },
            cb_failure_threshold: if d1 { 0 } else { r.get("cb_failure_threshold") },
            cb_cooldown_s: if d1 { 60 } else { r.get("cb_cooldown_s") }, extra_headers: json_column(r, "extra_headers"),
            enabled: r.get::<i64, _>("enabled") == 1, keys: by_provider.remove(&id).unwrap_or_default(),
        } });
    }
    let mut route_names = HashMap::new();
    let routes = load_routes(pool)
        .await?
        .into_iter()
        .map(|r| {
            route_names.insert(r.id, r.name.clone());
            RouteBackup {
                name: r.name,
                model_patterns: r.model_patterns,
                is_default: r.is_default,
                position: r.position,
                provider_names: r.provider_ids.iter().filter_map(|id| names.get(id).cloned()).collect(),
            }
        })
        .collect();
    let error_rules = rows(pool, "SELECT * FROM error_rules ORDER BY id")
        .await?
        .iter()
        .map(|r| {
            let id: Option<i64> = r.get("provider_id");
            row! { r => ErrorRuleBackup { priority, status_codes, body_regex, cooldown_s, note } with {
                provider_name: id.and_then(|id| names.get(&id).cloned()),
                action: ErrorAction::parse(r.get("action")).unwrap_or(ErrorAction::UpstreamError), enabled: r.get::<i64, _>("enabled") == 1,
                origin: RuleOrigin::parse(r.try_get("origin").unwrap_or("rule")),
            } }
        })
        .collect();
    let gateway_keys = rows(pool, GATEWAY_KEYS)
        .await?
        .iter()
        .map(|r| {
            let key = if d1 {
                let enabled = r.get::<i64, _>("enabled") == 1;
                GatewayKey {
                    name: r.get("name"),
                    key_hash: r.get("key_hash"),
                    key_prefix: r.get("key_prefix"),
                    route_id: r.get("route_id"),
                    enabled,
                    disabled_reason: (!enabled).then(|| "manual".to_string()),
                    ..Default::default()
                }
            } else {
                parse_gateway_key_row(r)
            };
            let model_map = key
                .model_map
                .into_iter()
                .filter_map(|(pattern, target)| {
                    let provider_name = names.get(&target.provider_id)?.clone();
                    Some((pattern, GatewayModelTargetBackup { provider_name, model: target.model }))
                })
                .collect();
            GatewayKeyBackup {
                name: key.name,
                key_hash: key.key_hash,
                key_prefix: key.key_prefix,
                route_name: key.route_id.and_then(|id| route_names.get(&id).cloned()),
                model_map,
                rpm_limit: key.rpm_limit,
                max_concurrency: key.max_concurrency,
                spend_limit_nano_usd: key.spend_limit_nano_usd,
                spend_total_nano_usd: key.spend_total_nano_usd,
                enabled: key.enabled,
                disabled_reason: key.disabled_reason,
            }
        })
        .collect();
    let settings = sqlx::query_as(SETTINGS).fetch_all(pool).await?.into_iter().collect();
    let prices = rows(pool, if d1 { "SELECT * FROM model_prices" } else { "SELECT * FROM model_prices ORDER BY model" }).await;
    let aliases = sqlx::query_as(ALIASES).fetch_all(pool).await;
    // Both pricing tables were optional in legacy databases.
    let prices = if d1 { prices.unwrap_or_default() } else { prices? };
    let bundle = ConfigBackupBundle {
        version: 1,
        exported_at: now_ms(),
        providers,
        routes,
        error_rules,
        gateway_keys,
        settings,
        model_prices: prices.iter().map(parse_price_row).collect(),
        model_price_aliases: if d1 { aliases.unwrap_or_default() } else { aliases? },
    };
    Ok((bundle, total_keys))
}

/// Restore configuration atomically from a `ConfigBackupBundle`, preserving IDs for matching keys.
pub async fn restore_config_bundle(pool: &SqlitePool, bundle: &ConfigBackupBundle, allow_private_upstreams: bool) -> Result<()> {
    // Validate all URLs before touching DB
    for p in &bundle.providers {
        crate::security::validate_upstream_url(&p.base_url, allow_private_upstreams).with_context(|| format!("invalid base_url for provider '{}'", p.name))?;
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    // In-flight requests refer to the local row id. New hashes use SQLite's AUTOINCREMENT sequence and can never inherit a previously issued id.
    let existing_keys: HashMap<String, _> = sqlx::query("SELECT id, key_hash, spend_total_nano_usd, disabled_reason FROM gateway_keys")
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|row| (row.get("key_hash"), row))
        .collect();
    for statement in [
        "DELETE FROM route_providers",
        "DELETE FROM gateway_keys",
        "DELETE FROM error_rules",
        "DELETE FROM provider_keys",
        "DELETE FROM providers",
        "DELETE FROM routes",
        "DELETE FROM model_price_aliases",
        "DELETE FROM model_prices",
    ] {
        sqlx::query(statement).execute(&mut *tx).await?;
    }
    let mut provider_ids: HashMap<String, i64> = HashMap::new();
    for p in &bundle.providers {
        let res = execute!(&mut *tx, "INSERT INTO providers (
                name, provider_type, base_url, formats, protocol_mode, key_strategy,
                model_map, models, model_allowlist, balance_mode, balance_path, balance_field,
                balance_divisor, recheck_mode, recheck_hours, test_model, parse_usage,
                supports_streaming, timeout_ms, stream_idle_timeout_ms, max_concurrency,
                cb_failure_threshold, cb_cooldown_s, extra_headers, enabled
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)";
            &p.name, &p.provider_type, &p.base_url, serde_json::to_string(&p.formats)?, p.protocol_mode.as_str(),
            p.key_strategy.as_str(), serde_json::to_string(&p.model_map)?, serde_json::to_string(&p.models)?,
            p.model_allowlist, p.balance_mode.as_str(), &p.balance_path, &p.balance_field, p.balance_divisor,
            p.recheck_mode.as_str(), p.recheck_hours, &p.test_model, p.parse_usage, p.supports_streaming, p.timeout_ms,
            p.stream_idle_timeout_ms, p.max_concurrency, p.cb_failure_threshold, p.cb_cooldown_s,
            serde_json::to_string(&p.extra_headers)?, p.enabled
        )
        .await?;
        let pid = res.last_insert_rowid();
        provider_ids.insert(p.name.clone(), pid);
        for k in &p.keys {
            execute!(&mut *tx, "INSERT INTO provider_keys (
                    provider_id, alias, key_enc, key_hint, priority, weight, max_concurrency,
                    status, status_reason, status_code
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)";
                pid, &k.alias, &k.key_enc, &k.key_hint, k.priority, k.weight.max(1), k.max_concurrency, k.status.as_str(),
                &k.status_reason, k.status_code
            )
            .await?;
        }
    }
    let mut route_ids: HashMap<String, i64> = HashMap::new();
    for r in &bundle.routes {
        let res = execute!(&mut *tx, "INSERT INTO routes (name, model_patterns, is_default, position) VALUES (?, ?, ?, ?)";
            &r.name, serde_json::to_string(&r.model_patterns)?, r.is_default, r.position
        )
        .await?;
        let rid = res.last_insert_rowid();
        route_ids.insert(r.name.clone(), rid);
        for (pos, pname) in r.provider_names.iter().enumerate() {
            if let Some(&pid) = provider_ids.get(pname) {
                execute!(&mut *tx, "INSERT OR IGNORE INTO route_providers (route_id, provider_id, position) VALUES (?, ?, ?)";
                    rid, pid, pos as i64
                )
                .await?;
            }
        }
    }
    if !bundle.routes.iter().any(|route| route.is_default) {
        sqlx::query("INSERT INTO routes (name, model_patterns, is_default, position) VALUES ('default', '[]', 1, 1000)").execute(&mut *tx).await?;
    }
    for er in &bundle.error_rules {
        let pid = er.provider_name.as_ref().and_then(|n| provider_ids.get(n).copied());
        execute!(&mut *tx, "INSERT INTO error_rules (provider_id, priority, status_codes, body_regex, action, cooldown_s, note, enabled, origin)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)";
            pid, er.priority, &er.status_codes, &er.body_regex, er.action.as_str(), None::<i64>, &er.note, er.enabled,
            er.origin.as_str()
        )
        .await?;
    }
    for gk in &bundle.gateway_keys {
        let existing = existing_keys.get(&gk.key_hash);
        let gateway_key_id = existing.map(|row| row.get::<i64, _>("id"));
        let rid = gk.route_name.as_ref().and_then(|n| route_ids.get(n).copied());
        let model_map: BTreeMap<String, GatewayModelTarget> = gk
            .model_map
            .iter()
            .filter_map(|(pattern, target)| {
                let provider_id = *provider_ids.get(&target.provider_name)?;
                Some((pattern.clone(), GatewayModelTarget { provider_id, model: target.model.clone() }))
            })
            .collect();
        // An older backup must not erase newer charges or acknowledge unknown spend.
        let previous_total = existing.map_or(0, |row| row.get::<i64, _>("spend_total_nano_usd"));
        let previous_reason = existing.and_then(|row| row.get::<Option<String>, _>("disabled_reason"));
        let spend_total_nano_usd = gk.spend_total_nano_usd.max(previous_total);
        let reason = gk.disabled_reason.as_deref();
        let disabled_reason = gateway_key_disabled_reason(
            previous_reason.as_deref() == Some("manual") || reason == Some("manual") || (!gk.enabled && !matches!(reason, Some("unknown_cost" | "spend_limit"))),
            previous_reason.as_deref() == Some("unknown_cost") || reason == Some("unknown_cost"),
            gk.spend_limit_nano_usd,
            spend_total_nano_usd,
        );
        execute!(&mut *tx, "INSERT INTO gateway_keys (
                id, name, key_hash, key_prefix, route_id, model_map, rpm_limit, max_concurrency,
                spend_limit_nano_usd, spend_total_nano_usd, enabled, disabled_reason
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)";
            gateway_key_id, &gk.name, &gk.key_hash, &gk.key_prefix, rid, serde_json::to_string(&model_map)?, gk.rpm_limit,
            gk.max_concurrency, gk.spend_limit_nano_usd, spend_total_nano_usd, disabled_reason.is_none(), disabled_reason
        )
        .await?;
    }
    for (k, v) in &bundle.settings {
        execute!(&mut *tx, "INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value";
            k, v
        )
        .await?;
    }
    for mp in &bundle.model_prices {
        execute!(&mut *tx, "INSERT INTO model_prices (model, catalog_base, override_base, catalog_tier, override_tier, catalog_imported)
             VALUES (?, ?, ?, ?, ?, ?)";
            &mp.model, serde_json::to_string(&mp.catalog_base)?, serde_json::to_string(&mp.override_base)?,
            serde_json::to_string(&mp.catalog_tier)?, serde_json::to_string(&mp.override_tier)?, mp.catalog_imported
        )
        .await?;
    }
    for al in &bundle.model_price_aliases {
        execute!(&mut *tx, "INSERT OR IGNORE INTO model_price_aliases (upstream_model, priced_model) VALUES (?, ?)";
            &al.upstream_model, &al.priced_model
        )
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
    target_pool: &SqlitePool, legacy_db_path: &Path, legacy_encryption_key: Option<&str>, target_encryption_key: &str, allow_private_upstreams: bool,
) -> Result<(usize, usize, usize)> {
    let url = format!("sqlite://{}?mode=ro", legacy_db_path.display());
    let src_pool =
        SqlitePoolOptions::new().max_connections(2).connect(&url).await.with_context(|| format!("failed to open legacy SQLite database {}", legacy_db_path.display()))?;
    let keys = LegacyKeys { old: legacy_encryption_key, new: target_encryption_key };
    let (bundle, total_keys) = read_bundle(&src_pool, Some(keys)).await?;
    restore_config_bundle(target_pool, &bundle, allow_private_upstreams).await?;
    Ok((bundle.providers.len(), total_keys, bundle.routes.len()))
}
