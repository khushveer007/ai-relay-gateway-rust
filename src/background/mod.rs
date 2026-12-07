use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tokio::sync::{mpsc, Semaphore};
use tokio::task::JoinHandle;

use crate::crypto::decrypt_secret;
use crate::db::models::{
    now_ms, BalanceMode, KeyStatePatch, KeyStatus, Provider, ProviderKey, RecheckMode,
    RequestLogEntry,
};
use crate::db::{
    bump_config_version, cleanup_rolled_logs, insert_request_logs_batch, purge_expired_sessions,
    rollup_completed_days,
};
use crate::domain::pricing::{parse_litellm_catalog, parse_openrouter_catalog};
use crate::domain::runtime::patch_for_action;
use crate::state::AppState;

pub const LITELLM_CATALOG_URL: &str =
    "https://raw.githubusercontent.com/BerriAI/litellm/main/model_prices_and_context_window.json";
pub const OPENROUTER_CATALOG_URL: &str = "https://openrouter.ai/api/v1/models";

#[derive(Debug, Clone, Serialize)]
pub struct PriceSyncReport {
    pub source: String,
    pub synced: usize,
    pub observed_models: usize,
    pub total_catalog_entries: usize,
    pub synced_at: i64,
}

const LOG_BATCH_MAX: usize = 64;
const LOG_FLUSH_INTERVAL: Duration = Duration::from_millis(100);
const MAINTENANCE_CONCURRENCY: usize = 4;

#[derive(Debug, Clone, Serialize)]
pub struct RecheckOutcome {
    pub key_id: i64,
    pub result: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MaintenanceReport {
    pub cooldowns_cleared: u64,
    pub rechecks: Vec<RecheckOutcome>,
    pub balances_refreshed: usize,
    pub models_refreshed: usize,
    pub health_checked: usize,
    pub logs_deleted: u64,
    pub sessions_purged: u64,
}

/// Spawn all supervised background services and return their handles for graceful shutdown.
pub fn spawn_background_services(
    state: AppState,
    log_rx: mpsc::Receiver<RequestLogEntry>,
) -> Vec<JoinHandle<()>> {
    let mut handles = Vec::new();

    // 1. Batched request log writer (always active, even in tests)
    handles.push(tokio::spawn(run_log_writer(state.clone(), log_rx)));

    if !state.config.background_workers_enabled {
        return handles;
    }

    // 2. Cooldown recovery + exhausted key recheck + balance refresh + model cache refresh (every 60s)
    handles.push(tokio::spawn(run_key_and_cache_worker(state.clone())));

    // 3. Provider health monitor (interval configured in settings, default 300s)
    handles.push(tokio::spawn(run_health_monitor_worker(state.clone())));

    // 4. Daily cost rollup, log retention cleanup, session purge, and SQLite WAL maintenance (hourly)
    handles.push(tokio::spawn(run_db_maintenance_worker(state)));

    handles
}

async fn run_log_writer(state: AppState, mut rx: mpsc::Receiver<RequestLogEntry>) {
    let mut batch: Vec<RequestLogEntry> = Vec::with_capacity(LOG_BATCH_MAX);
    let mut interval = tokio::time::interval(LOG_FLUSH_INTERVAL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            maybe = rx.recv() => {
                match maybe {
                    Some(entry) => {
                        batch.push(entry);
                        while batch.len() < LOG_BATCH_MAX {
                            match rx.try_recv() {
                                Ok(e) => batch.push(e),
                                Err(_) => break,
                            }
                        }
                        if batch.len() >= LOG_BATCH_MAX {
                            flush_logs(&state, &mut batch).await;
                        }
                    }
                    None => {
                        flush_logs(&state, &mut batch).await;
                        break;
                    }
                }
            }
            _ = interval.tick() => {
                if !batch.is_empty() {
                    flush_logs(&state, &mut batch).await;
                }
            }
            _ = state.shutdown.cancelled() => {
                // Drain remaining queued entries cleanly
                while let Ok(e) = rx.try_recv() {
                    batch.push(e);
                }
                flush_logs(&state, &mut batch).await;
                break;
            }
        }
    }
}

async fn flush_logs(state: &AppState, batch: &mut Vec<RequestLogEntry>) {
    if batch.is_empty() {
        return;
    }
    if let Err(err) = insert_request_logs_batch(&state.db, batch).await {
        tracing::error!(error = %err, count = batch.len(), "failed to flush request log batch");
    }
    batch.clear();
}

async fn run_key_and_cache_worker(state: AppState) {
    let mut tick = tokio::time::interval(Duration::from_secs(60));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    tick.tick().await; // skip immediate tick at boot

    loop {
        tokio::select! {
            _ = state.shutdown.cancelled() => break,
            _ = tick.tick() => {
                if let Err(err) = clear_expired_cooldowns(&state).await {
                    tracing::warn!(error = %err, "cooldown recovery tick failed");
                }
                let _ = run_due_rechecks(&state, 8).await;
                let _ = run_stale_balance_refresh(&state, 8).await;
                let _ = run_stale_model_refresh(&state, 4).await;
            }
        }
    }
}

async fn run_health_monitor_worker(state: AppState) {
    loop {
        let interval_s = state
            .runtime
            .config
            .load()
            .settings
            .health_check_interval_s
            .clamp(30, 86_400) as u64;
        tokio::select! {
            _ = state.shutdown.cancelled() => break,
            _ = tokio::time::sleep(Duration::from_secs(interval_s)) => {
                let _ = run_provider_health_checks(&state).await;
            }
        }
    }
}

async fn run_db_maintenance_worker(state: AppState) {
    let mut tick = tokio::time::interval(Duration::from_secs(3600));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    tick.tick().await;

    loop {
        tokio::select! {
            _ = state.shutdown.cancelled() => {
                let _ = sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)").execute(&state.db).await;
                break;
            }
            _ = tick.tick() => {
                let now = now_ms();
                if let Err(err) = rollup_completed_days(&state.db, now).await {
                    tracing::warn!(error = %err, "daily cost rollup failed");
                }
                if let Err(err) = cleanup_rolled_logs(&state.db, now).await {
                    tracing::warn!(error = %err, "log cleanup failed");
                }
                let _ = purge_expired_sessions(&state.db).await;
                // Auto-refresh pricing catalog every 24h if at least once synced or providers exist
                if should_auto_sync_prices(&state, now).await {
                    if let Err(err) = sync_pricing_catalog(&state, "litellm", true).await {
                        tracing::debug!(error = %err, "scheduled pricing catalog sync skipped/failed");
                    }
                }
                let _ = sqlx::query("PRAGMA wal_checkpoint(PASSIVE)").execute(&state.db).await;
                let _ = sqlx::query("PRAGMA optimize").execute(&state.db).await;
            }
        }
    }
}

/// Clear all rate-limited keys whose `cooldown_until` has expired.
pub async fn clear_expired_cooldowns(state: &AppState) -> anyhow::Result<u64> {
    let now = now_ms();
    let res = sqlx::query(
        "UPDATE provider_keys
            SET status = 'active', status_reason = NULL, cooldown_until = NULL, status_changed_at = ?
          WHERE status = 'rate_limited' AND cooldown_until IS NOT NULL AND cooldown_until <= ?",
    )
    .bind(now)
    .bind(now)
    .execute(&state.db)
    .await?;
    let cleared = res.rows_affected();
    if cleared > 0 {
        let mut tx = state.db.begin().await?;
        crate::db::bump_config_version(&mut tx).await?;
        tx.commit().await?;
        let _ = state.reload_config().await;
    }
    Ok(cleared)
}

/// Re-check a single exhausted key (balance endpoint -> optional 1-token test request).
pub async fn recheck_key(
    state: &AppState,
    provider: &Provider,
    key: &ProviderKey,
) -> RecheckOutcome {
    if key.status != KeyStatus::Exhausted {
        return RecheckOutcome {
            key_id: key.id,
            result: "skipped".to_string(),
            detail: format!("key is {}", key.status.as_str()),
        };
    }

    let now = now_ms();
    let bal = state
        .upstream
        .check_balance(provider, key, state.config.encryption_key.as_str())
        .await;

    if let Some(amount) = bal.balance {
        let _ = sqlx::query(
            "UPDATE provider_keys SET balance = ?, balance_checked_at = ? WHERE id = ? AND status = 'exhausted'",
        )
        .bind(amount)
        .bind(now)
        .bind(key.id)
        .execute(&state.db)
        .await;

        if amount > 0.0 {
            if state
                .apply_key_patch(key, KeyStatePatch::active(), false)
                .await
                .unwrap_or(false)
            {
                return RecheckOutcome {
                    key_id: key.id,
                    result: "reactivated".to_string(),
                    detail: format!("balance {amount}"),
                };
            }
            return RecheckOutcome {
                key_id: key.id,
                result: "skipped".to_string(),
                detail: "Key state changed during recheck.".to_string(),
            };
        }
    }

    let mut detail = if let Some(amount) = bal.balance {
        format!("balance {amount}")
    } else if let Some(ref e) = bal.error {
        format!("no balance info ({e})")
    } else {
        "no balance info".to_string()
    };

    if bal.balance.is_none() && provider.recheck_mode == RecheckMode::Auto {
        let cfg = state.runtime.config.load_full();
        let test = state
            .upstream
            .test_key(
                provider,
                key,
                &cfg.rules,
                state.config.encryption_key.as_str(),
            )
            .await;
        if test.ok {
            if state
                .apply_key_patch(key, KeyStatePatch::active(), false)
                .await
                .unwrap_or(false)
            {
                return RecheckOutcome {
                    key_id: key.id,
                    result: "reactivated".to_string(),
                    detail: format!("test request ok ({} ms)", test.ms),
                };
            }
            return RecheckOutcome {
                key_id: key.id,
                result: "skipped".to_string(),
                detail: "Key state changed during recheck.".to_string(),
            };
        }
        detail.push_str(&format!("; test: {}", test.message));
        if let Some(cls) = test.cls {
            if cls.action != crate::db::models::ErrorAction::Exhausted {
                if let Some(patch) = patch_for_action(
                    provider,
                    cls.action,
                    &cls.reason,
                    cls.cooldown_s,
                    test.status,
                    now,
                ) {
                    let _ = state.apply_key_patch(key, patch, false).await;
                    return RecheckOutcome {
                        key_id: key.id,
                        result: "still_exhausted".to_string(),
                        detail,
                    };
                }
            }
        }
    }

    let next_at = now + (provider.recheck_hours * 3_600_000.0) as i64;
    let res = sqlx::query(
        "UPDATE provider_keys SET next_recheck_at = ? WHERE id = ? AND status = 'exhausted'",
    )
    .bind(next_at)
    .bind(key.id)
    .execute(&state.db)
    .await;
    if res.map(|r| r.rows_affected() == 0).unwrap_or(true) {
        return RecheckOutcome {
            key_id: key.id,
            result: "skipped".to_string(),
            detail: "Key state changed during recheck.".to_string(),
        };
    }
    let _ = state.reload_config().await;
    RecheckOutcome {
        key_id: key.id,
        result: "still_exhausted".to_string(),
        detail,
    }
}

pub async fn run_due_rechecks(state: &AppState, max_items: usize) -> Vec<RecheckOutcome> {
    let now = now_ms();
    let cfg = state.runtime.config.load_full();
    let mut due: Vec<(Provider, ProviderKey)> = Vec::new();
    for (&pid, keys) in &cfg.keys_by_provider {
        let Some(p) = cfg.providers.get(&pid) else {
            continue;
        };
        if !p.enabled || p.recheck_mode == RecheckMode::Manual {
            continue;
        }
        for k in keys {
            if k.status == KeyStatus::Exhausted && k.next_recheck_at.is_some_and(|t| t <= now) {
                due.push((p.clone(), k.clone()));
            }
        }
    }
    due.sort_by_key(|(_, k)| k.next_recheck_at.unwrap_or(0));
    due.truncate(max_items);

    let sem = Arc::new(Semaphore::new(MAINTENANCE_CONCURRENCY));
    let mut handles = Vec::with_capacity(due.len());
    for (p, k) in due {
        let st = state.clone();
        let sem = Arc::clone(&sem);
        handles.push(tokio::spawn(async move {
            let _permit = sem.acquire_owned().await.ok();
            recheck_key(&st, &p, &k).await
        }));
    }

    let mut outcomes = Vec::new();
    for h in handles {
        if let Ok(o) = h.await {
            outcomes.push(o);
        }
    }
    outcomes
}

pub async fn run_stale_balance_refresh(state: &AppState, max_items: usize) -> usize {
    let now = now_ms();
    let cfg = state.runtime.config.load_full();
    let stale_before = now - (cfg.settings.balance_refresh_hours * 3_600_000.0) as i64;
    let mut stale: Vec<(Provider, ProviderKey)> = Vec::new();
    for (&pid, keys) in &cfg.keys_by_provider {
        let Some(p) = cfg.providers.get(&pid) else {
            continue;
        };
        if !p.enabled || p.balance_mode == BalanceMode::None {
            continue;
        }
        for k in keys {
            if k.status == KeyStatus::Active && k.balance_checked_at.unwrap_or(0) < stale_before {
                stale.push((p.clone(), k.clone()));
            }
        }
    }
    stale.sort_by_key(|(_, k)| k.balance_checked_at.unwrap_or(0));
    stale.truncate(max_items);

    let sem = Arc::new(Semaphore::new(MAINTENANCE_CONCURRENCY));
    let mut handles = Vec::with_capacity(stale.len());
    for (p, k) in stale {
        let st = state.clone();
        let sem = Arc::clone(&sem);
        handles.push(tokio::spawn(async move {
            let _permit = sem.acquire_owned().await.ok();
            let bal = st
                .upstream
                .check_balance(&p, &k, st.config.encryption_key.as_str())
                .await;
            let res = sqlx::query(
                "UPDATE provider_keys
                    SET balance = COALESCE(?, balance), balance_checked_at = ?
                  WHERE id = ? AND status = 'active'",
            )
            .bind(bal.balance)
            .bind(now_ms())
            .bind(k.id)
            .execute(&st.db)
            .await;
            res.map(|r| r.rows_affected() > 0).unwrap_or(false)
        }));
    }

    let mut updated = 0usize;
    for h in handles {
        if h.await.unwrap_or(false) {
            updated += 1;
        }
    }
    if updated > 0 {
        let _ = state.reload_config().await;
    }
    updated
}

pub async fn run_stale_model_refresh(state: &AppState, max_items: usize) -> usize {
    let now = now_ms();
    let cfg = state.runtime.config.load_full();
    let stale_before = now - (cfg.settings.model_refresh_hours * 3_600_000.0) as i64;
    let mut due: Vec<(Provider, ProviderKey)> = Vec::new();
    for p in cfg.providers.values() {
        if !p.enabled || p.models_fetched_at.unwrap_or(0) >= stale_before {
            continue;
        }
        if let Some(keys) = cfg.keys_by_provider.get(&p.id) {
            if let Some(active) = keys.iter().find(|k| k.status == KeyStatus::Active) {
                due.push((p.clone(), active.clone()));
            }
        }
    }
    due.sort_by_key(|(p, _)| p.models_fetched_at.unwrap_or(0));
    due.truncate(max_items);

    let mut refreshed = 0usize;
    for (p, k) in due {
        let Ok(api_key) = decrypt_secret(&k.key_enc, state.config.encryption_key.as_str()) else {
            continue;
        };
        if let Ok(models) = state
            .upstream
            .fetch_models(&p.base_url, &p.extra_headers, api_key.as_str(), false)
            .await
        {
            if let Ok(json_str) = serde_json::to_string(&models) {
                if sqlx::query(
                    "UPDATE providers SET models = ?, models_fetched_at = ? WHERE id = ?",
                )
                .bind(json_str)
                .bind(now_ms())
                .bind(p.id)
                .execute(&state.db)
                .await
                .is_ok()
                {
                    refreshed += 1;
                }
            }
        }
    }
    if refreshed > 0 {
        let _ = state.reload_config().await;
    }
    refreshed
}

pub async fn run_provider_health_checks(state: &AppState) -> usize {
    let cfg = state.runtime.config.load_full();
    let mut targets: Vec<(Provider, ProviderKey)> = Vec::new();
    for p in cfg.providers.values() {
        if !p.enabled {
            continue;
        }
        if let Some(keys) = cfg.keys_by_provider.get(&p.id) {
            if let Some(k) = keys.iter().find(|k| k.status == KeyStatus::Active) {
                targets.push((p.clone(), k.clone()));
            }
        }
    }

    let sem = Arc::new(Semaphore::new(MAINTENANCE_CONCURRENCY));
    let mut handles = Vec::with_capacity(targets.len());
    for (p, k) in targets {
        let st = state.clone();
        let sem = Arc::clone(&sem);
        handles.push(tokio::spawn(async move {
            let _permit = sem.acquire_owned().await.ok();
            let Ok(api_key) = decrypt_secret(&k.key_enc, st.config.encryption_key.as_str()) else {
                return false;
            };
            let probe = st.upstream.health_probe(&p, api_key.as_str()).await;
            let status_str = if probe.healthy { "healthy" } else { "unhealthy" };
            let err_opt = if probe.healthy {
                None
            } else {
                Some(probe.detail.clone())
            };
            let _ = sqlx::query(
                "UPDATE providers SET health_status = ?, last_health_check_at = ?, last_health_error = ? WHERE id = ?",
            )
            .bind(status_str)
            .bind(now_ms())
            .bind(err_opt)
            .bind(p.id)
            .execute(&st.db)
            .await;
            if probe.healthy {
                st.runtime
                    .provider_circuit(p.id)
                    .record_success(probe.ms as f64);
            }
            true
        }));
    }

    let mut checked = 0usize;
    for h in handles {
        if h.await.unwrap_or(false) {
            checked += 1;
        }
    }
    if checked > 0 {
        let _ = state.reload_config().await;
    }
    checked
}

/// Run a full on-demand maintenance cycle (triggered via admin UI/API).
pub async fn run_full_maintenance(state: &AppState) -> anyhow::Result<MaintenanceReport> {
    let cooldowns_cleared = clear_expired_cooldowns(state).await?;
    let rechecks = run_due_rechecks(state, 16).await;
    let balances_refreshed = run_stale_balance_refresh(state, 16).await;
    let models_refreshed = run_stale_model_refresh(state, 8).await;
    let health_checked = run_provider_health_checks(state).await;

    let now = now_ms();
    rollup_completed_days(&state.db, now).await?;
    let logs_deleted = cleanup_rolled_logs(&state.db, now).await?;
    let sessions_purged = purge_expired_sessions(&state.db).await?;
    let _ = sqlx::query("PRAGMA wal_checkpoint(PASSIVE)")
        .execute(&state.db)
        .await;
    let _ = sqlx::query("PRAGMA optimize").execute(&state.db).await;

    Ok(MaintenanceReport {
        cooldowns_cleared,
        rechecks,
        balances_refreshed,
        models_refreshed,
        health_checked,
        logs_deleted,
        sessions_purged,
    })
}

async fn should_auto_sync_prices(state: &AppState, now: i64) -> bool {
    let last_sync: i64 =
        sqlx::query_scalar("SELECT value FROM settings WHERE key = 'prices_synced_at'")
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten()
            .and_then(|s: String| s.parse::<i64>().ok())
            .unwrap_or(0);
    now - last_sync >= 24 * 3_600_000
}

/// Automatically fetch and import up-to-date model pricing from LiteLLM or OpenRouter catalogs.
/// Preserves any manual price overrides the operator has configured.
pub async fn sync_pricing_catalog(
    state: &AppState,
    source: &str,
    include_popular: bool,
) -> anyhow::Result<PriceSyncReport> {
    let (norm_source, url) = match source.trim().to_ascii_lowercase().as_str() {
        "openrouter" => ("openrouter", OPENROUTER_CATALOG_URL),
        _ => ("litellm", LITELLM_CATALOG_URL),
    };

    let observed_rows: Vec<(String,)> = sqlx::query_as(
        "SELECT DISTINCT upstream_model AS model FROM request_logs
           WHERE upstream_model IS NOT NULL AND upstream_model <> ''
         UNION SELECT value FROM providers, json_each(CASE WHEN json_valid(models) THEN models ELSE '[]' END)
           WHERE json_each.type = 'text'
         UNION SELECT value FROM providers, json_each(CASE WHEN json_valid(model_map) THEN model_map ELSE '{}' END)
           WHERE json_each.type = 'text'
         UNION SELECT upstream_model FROM model_price_aliases
         UNION SELECT priced_model FROM model_price_aliases",
    )
    .fetch_all(&state.db)
    .await?;
    let observed_models: Vec<String> = observed_rows.into_iter().map(|(m,)| m).collect();

    let resp = state
        .upstream
        .http()
        .get(url)
        .header(
            reqwest::header::USER_AGENT,
            concat!("ai-relay-gateway/", env!("CARGO_PKG_VERSION")),
        )
        .timeout(Duration::from_secs(25))
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("failed to fetch {norm_source} pricing catalog: {e}"))?;

    if !resp.status().is_success() {
        anyhow::bail!(
            "{norm_source} pricing catalog returned HTTP {}",
            resp.status().as_u16()
        );
    }

    let json_val: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| anyhow::anyhow!("invalid JSON in {norm_source} pricing catalog: {e}"))?;

    let (entries, total_catalog_entries) = if norm_source == "openrouter" {
        parse_openrouter_catalog(&json_val, &observed_models, include_popular, 500)
    } else {
        parse_litellm_catalog(&json_val, &observed_models, include_popular, 500)
    };

    let synced_at = now_ms();
    let mut tx = state.db.begin().await?;
    for entry in &entries {
        sqlx::query(
            "INSERT INTO model_prices (model, catalog_base, catalog_tier, catalog_imported)
             VALUES (?, ?, ?, 1)
             ON CONFLICT(model) DO UPDATE SET
               catalog_base = excluded.catalog_base,
               catalog_tier = excluded.catalog_tier,
               catalog_imported = 1",
        )
        .bind(&entry.model)
        .bind(serde_json::to_string(&entry.base)?)
        .bind(serde_json::to_string(&entry.tier)?)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES ('prices_synced_at', ?)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(synced_at.to_string())
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES ('prices_sync_source', ?)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(norm_source)
    .execute(&mut *tx)
    .await?;
    bump_config_version(&mut tx).await?;
    tx.commit().await?;

    state.reload_config().await?;
    Ok(PriceSyncReport {
        source: norm_source.to_string(),
        synced: entries.len(),
        observed_models: observed_models.len(),
        total_catalog_entries,
        synced_at,
    })
}
