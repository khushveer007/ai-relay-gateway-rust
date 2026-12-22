use crate::crypto::decrypt_secret;
use crate::db::models::{now_ms, BalanceMode, ErrorAction, KeyStatePatch, KeyStatus, Provider, ProviderKey, RecheckMode, RequestLogEntry};
use crate::db::{bump_config_version, cleanup_rolled_logs, purge_expired_sessions, rollup_completed_days, ConfigSnapshot};
use crate::domain::pricing::{parse_litellm_catalog, parse_openrouter_catalog};
use crate::domain::runtime::patch_for_action;
use crate::state::AppState;
use serde::Serialize;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, Semaphore};
use tokio::task::JoinHandle;
pub const LITELLM_CATALOG_URL: &str = "https://raw.githubusercontent.com/BerriAI/litellm/main/model_prices_and_context_window.json";
pub const OPENROUTER_CATALOG_URL: &str = "https://openrouter.ai/api/v1/models";
fields! { #[derive(Debug, Clone, Serialize)] PriceSyncReport {
    source: String, synced: usize, observed_models: usize, total_catalog_entries: usize, synced_at: i64,
}}
const LOG_BATCH_MAX: usize = 64;
const LOG_FLUSH_INTERVAL: Duration = Duration::from_millis(100);
const MAINTENANCE_CONCURRENCY: usize = 4;
fields! { #[derive(Debug, Clone, Serialize)] RecheckOutcome { key_id: i64, result: String, detail: String, }}
fields! { #[derive(Debug, Clone, Serialize)] MaintenanceReport {
    cooldowns_cleared: u64, rechecks: Vec<RecheckOutcome>, balances_refreshed: usize, models_refreshed: usize, health_checked: usize,
    logs_deleted: u64, sessions_purged: u64,
}}
/// Spawn all supervised background services and return their handles for graceful shutdown.
pub fn spawn_background_services(state: AppState, log_rx: mpsc::Receiver<RequestLogEntry>) -> Vec<JoinHandle<()>> {
    // Tests also require the log writer, independently of the periodic workers.
    let mut handles = vec![tokio::spawn(run_log_writer(state.clone(), log_rx))];
    if state.config.background_workers_enabled {
        handles.push(tokio::spawn(run_key_and_cache_worker(state.clone())));
        handles.push(tokio::spawn(run_health_monitor_worker(state.clone())));
        handles.push(tokio::spawn(run_db_maintenance_worker(state)));
    }
    handles
}
fn interval(period: Duration) -> tokio::time::Interval {
    let mut tick = tokio::time::interval(period);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    tick
}
async fn run_log_writer(state: AppState, mut rx: mpsc::Receiver<RequestLogEntry>) {
    let mut batch = Vec::with_capacity(LOG_BATCH_MAX);
    let mut tick = interval(LOG_FLUSH_INTERVAL);
    loop {
        tokio::select! {
            entry = rx.recv() => {
                let Some(entry) = entry else { break };
                batch.push(entry);
                while batch.len() < LOG_BATCH_MAX {
                    let Ok(entry) = rx.try_recv() else { break };
                    batch.push(entry);
                }
                if batch.len() < LOG_BATCH_MAX {
                    continue;
                }
            }
            _ = tick.tick() => {}
            _ = state.shutdown.cancelled() => {
                // Drain remaining queued entries cleanly.
                while let Ok(entry) = rx.try_recv() {
                    batch.push(entry);
                }
                break;
            }
        }
        if !batch.is_empty() {
            state.persist_request_logs(&mut batch).await;
            batch.clear();
        }
    }
    if !batch.is_empty() {
        state.persist_request_logs(&mut batch).await;
    }
}

async fn run_key_and_cache_worker(state: AppState) {
    let mut tick = interval(Duration::from_secs(60));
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
        let interval_s = state.runtime.config.load().settings.health_check_interval_s.clamp(30, 86_400) as u64;
        tokio::select! {
            _ = state.shutdown.cancelled() => break,
            _ = tokio::time::sleep(Duration::from_secs(interval_s)) => {
                let _ = run_provider_health_checks(&state).await;
            }
        }
    }
}
async fn run_db_maintenance_worker(state: AppState) {
    let mut tick = interval(Duration::from_secs(3600));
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
                checkpoint_and_optimize(&state).await;
            }
        }
    }
}

/// Clear any legacy rate-limited / cooling-down keys immediately.
pub async fn clear_expired_cooldowns(state: &AppState) -> anyhow::Result<u64> {
    let now = now_ms();
    let res = sqlx::query(
        "UPDATE provider_keys
            SET status = 'active', status_reason = NULL, status_code = NULL, cooldown_until = NULL, status_changed_at = ?
          WHERE status = 'rate_limited' OR cooldown_until IS NOT NULL",
    )
    .bind(now)
    .execute(&state.db)
    .await?;
    let cleared = res.rows_affected();
    if cleared > 0 {
        let mut tx = state.db.begin().await?;
        bump_config_version(&mut tx).await?;
        tx.commit().await?;
        let _ = state.reload_config().await;
    }
    Ok(cleared)
}

/// Re-check a single exhausted key (balance endpoint -> optional 1-token test request).
pub async fn recheck_key(state: &AppState, provider: &Provider, key: &ProviderKey) -> RecheckOutcome {
    let outcome = |result: &str, detail| RecheckOutcome { key_id: key.id, result: result.to_owned(), detail };
    let changed = || outcome("skipped", "Key state changed during recheck.".into());
    let reactivate = async |detail| {
        if state.apply_key_patch(key, KeyStatePatch::active(), false).await.unwrap_or(false) {
            outcome("reactivated", detail)
        } else {
            changed()
        }
    };
    if key.status != KeyStatus::Exhausted {
        return outcome("skipped", format!("key is {}", key.status.as_str()));
    }
    let now = now_ms();
    let secret = state.config.encryption_key.as_str();
    let bal = state.upstream.check_balance(provider, key, secret).await;
    let detail = if let Some(amount) = bal.balance {
        let _ = execute!(&state.db, "UPDATE provider_keys SET balance = ?, balance_checked_at = ? WHERE id = ? AND status = 'exhausted'";
            amount, now, key.id
        )
        .await;
        let detail = format!("balance {amount}");
        if amount > 0.0 {
            return reactivate(detail).await;
        }
        detail
    } else {
        let mut detail = match bal.error {
            Some(e) => format!("no balance info ({e})"),
            None => "no balance info".to_string(),
        };
        if provider.recheck_mode == RecheckMode::Auto {
            let cfg = state.runtime.config.load_full();
            let test = state.upstream.test_key(provider, key, &cfg.rules, secret).await;
            if test.ok {
                return reactivate(format!("test request ok ({} ms)", test.ms)).await;
            }
            detail.push_str(&format!("; test: {}", test.message));
            let patch = test
                .cls
                .filter(|cls| cls.action != ErrorAction::Exhausted)
                .and_then(|cls| patch_for_action(provider, cls.action, &cls.reason, cls.cooldown_s, test.status, now));
            if let Some(patch) = patch {
                let _ = state.apply_key_patch(key, patch, false).await;
                return outcome("still_exhausted", detail);
            }
        }
        detail
    };
    let next_at = now + (provider.recheck_hours * 3_600_000.0) as i64;
    let res = execute!(&state.db, "UPDATE provider_keys SET next_recheck_at = ? WHERE id = ? AND status = 'exhausted'";
        next_at, key.id
    )
    .await;
    if !res.is_ok_and(|r| r.rows_affected() > 0) {
        return changed();
    }
    let _ = state.reload_config().await;
    outcome("still_exhausted", detail)
}
type Target<'a> = (&'a Provider, &'a ProviderKey);
/// Sort on the snapshot so only the selected work needs owned copies.
fn due_keys(cfg: &ConfigSnapshot, limit: usize, due_at: impl Fn(&Provider, &ProviderKey) -> Option<i64>) -> Vec<Target<'_>> {
    let mut due = Vec::new();
    for (id, keys) in &cfg.keys_by_provider {
        let Some(p) = cfg.providers.get(id).filter(|p| p.enabled) else { continue };
        for key in keys {
            if let Some(time) = due_at(p, key) {
                due.push((time, (p, key)));
            }
        }
    }
    due.sort_by_key(|(time, _)| *time);
    due.into_iter().take(limit).map(|(_, target)| target).collect()
}

fn active_providers(cfg: &ConfigSnapshot) -> impl Iterator<Item = Target<'_>> {
    cfg.providers.values().filter(|p| p.enabled).filter_map(|p| {
        let key = cfg.keys_by_provider.get(&p.id)?.iter().find(|k| k.status == KeyStatus::Active)?;
        Some((p, key))
    })
}
/// Spawn all tasks with a shared concurrency cap and return results in target order.
async fn run_checks<T, F>(state: &AppState, targets: Vec<Target<'_>>, check: impl Fn(AppState, Provider, ProviderKey) -> F) -> Vec<T>
where
    T: Send + 'static,
    F: Future<Output = T> + Send + 'static,
{
    let sem = Arc::new(Semaphore::new(MAINTENANCE_CONCURRENCY));
    let mut handles = Vec::with_capacity(targets.len());
    for (p, key) in targets {
        let work = check(state.clone(), p.clone(), key.clone());
        let sem = Arc::clone(&sem);
        handles.push(tokio::spawn(async move {
            let _permit = sem.acquire_owned().await.ok();
            work.await
        }));
    }
    let mut results = Vec::new();
    for handle in handles {
        if let Ok(result) = handle.await {
            results.push(result);
        }
    }
    results
}

async fn finish_refresh(state: &AppState, count: usize) -> usize {
    if count > 0 {
        let _ = state.reload_config().await;
    }
    count
}
pub async fn run_due_rechecks(state: &AppState, max_items: usize) -> Vec<RecheckOutcome> {
    let now = now_ms();
    let cfg = state.runtime.config.load_full();
    let due = due_keys(&cfg, max_items, |p, k| k.next_recheck_at.filter(|&t| p.recheck_mode != RecheckMode::Manual && k.status == KeyStatus::Exhausted && t <= now));
    run_checks(state, due, |st, p, k| async move { recheck_key(&st, &p, &k).await }).await
}
pub async fn run_stale_balance_refresh(state: &AppState, max_items: usize) -> usize {
    let now = now_ms();
    let cfg = state.runtime.config.load_full();
    let stale_before = now - (cfg.settings.balance_refresh_hours * 3_600_000.0) as i64;
    let due = due_keys(&cfg, max_items, |p, k| {
        let last = k.balance_checked_at.unwrap_or(0);
        (p.balance_mode != BalanceMode::None && k.status == KeyStatus::Active && last < stale_before).then_some(last)
    });
    let results = run_checks(state, due, |st, p, k| async move {
        let bal = st.upstream.check_balance(&p, &k, st.config.encryption_key.as_str()).await;
        execute!(&st.db, "UPDATE provider_keys
                SET balance = COALESCE(?, balance), balance_checked_at = ?
              WHERE id = ? AND status = 'active'";
            bal.balance, now_ms(), k.id
        )
        .await
        .is_ok_and(|r| r.rows_affected() > 0)
    })
    .await;
    finish_refresh(state, results.into_iter().filter(|ok| *ok).count()).await
}

pub async fn run_stale_model_refresh(state: &AppState, max_items: usize) -> usize {
    let now = now_ms();
    let cfg = state.runtime.config.load_full();
    let stale_before = now - (cfg.settings.model_refresh_hours * 3_600_000.0) as i64;
    let mut due: Vec<_> = active_providers(&cfg).filter(|(p, _)| p.models_fetched_at.unwrap_or(0) < stale_before).collect();
    due.sort_by_key(|(p, _)| p.models_fetched_at.unwrap_or(0));
    let mut refreshed = 0;
    for (p, k) in due.into_iter().take(max_items) {
        let Ok(api_key) = decrypt_secret(&k.key_enc, state.config.encryption_key.as_str()) else { continue };
        let Ok(models) = state.upstream.fetch_models(&p.base_url, &p.extra_headers, &api_key, false).await else { continue };
        let Ok(json) = serde_json::to_string(&models) else { continue };
        if execute!(&state.db, "UPDATE providers SET models = ?, models_fetched_at = ? WHERE id = ?"; json, now_ms(), p.id).await.is_ok() {
            refreshed += 1;
        }
    }
    finish_refresh(state, refreshed).await
}

pub async fn run_provider_health_checks(state: &AppState) -> usize {
    let cfg = state.runtime.config.load_full();
    let targets = active_providers(&cfg).collect();
    let results = run_checks(state, targets, |st, p, k| async move {
        let Ok(api_key) = decrypt_secret(&k.key_enc, st.config.encryption_key.as_str()) else { return false };
        let probe = st.upstream.health_probe(&p, &api_key).await;
        let status = if probe.healthy { "healthy" } else { "unhealthy" };
        let _ = execute!(&st.db, "UPDATE providers SET health_status = ?, last_health_check_at = ?, last_health_error = ? WHERE id = ?";
            status, now_ms(), (!probe.healthy).then_some(probe.detail), p.id
        )
        .await;
        if probe.healthy {
            st.runtime.provider_circuit(p.id).record_success(probe.ms as f64);
        }
        true
    })
    .await;
    finish_refresh(state, results.into_iter().filter(|ok| *ok).count()).await
}
async fn checkpoint_and_optimize(state: &AppState) {
    let _ = sqlx::query("PRAGMA wal_checkpoint(PASSIVE)").execute(&state.db).await;
    let _ = sqlx::query("PRAGMA optimize").execute(&state.db).await;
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
    checkpoint_and_optimize(state).await;
    Ok(MaintenanceReport { cooldowns_cleared, rechecks, balances_refreshed, models_refreshed, health_checked, logs_deleted, sessions_purged })
}

async fn should_auto_sync_prices(state: &AppState, now: i64) -> bool {
    let last_sync: i64 = sqlx::query_scalar("SELECT value FROM settings WHERE key = 'prices_synced_at'")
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
pub async fn sync_pricing_catalog(state: &AppState, source: &str, include_popular: bool) -> anyhow::Result<PriceSyncReport> {
    let (norm_source, url) = match source.trim().to_ascii_lowercase().as_str() {
        "openrouter" => ("openrouter", OPENROUTER_CATALOG_URL),
        _ => ("litellm", LITELLM_CATALOG_URL),
    };
    let observed_models: Vec<String> = sqlx::query_scalar(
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
    let resp = state
        .upstream
        .http()
        .get(url)
        .header(reqwest::header::USER_AGENT, concat!("ai-relay-gateway/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(25))
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("failed to fetch {norm_source} pricing catalog: {e}"))?;
    if !resp.status().is_success() {
        anyhow::bail!("{norm_source} pricing catalog returned HTTP {}", resp.status().as_u16());
    }
    let json_val: serde_json::Value = resp.json().await.map_err(|e| anyhow::anyhow!("invalid JSON in {norm_source} pricing catalog: {e}"))?;
    let (entries, total_catalog_entries) = if norm_source == "openrouter" {
        parse_openrouter_catalog(&json_val, &observed_models, include_popular, 500)
    } else {
        parse_litellm_catalog(&json_val, &observed_models, include_popular, 500)
    };
    let synced_at = now_ms();
    let mut tx = state.db.begin().await?;
    for entry in &entries {
        execute!(&mut *tx, "INSERT INTO model_prices (model, catalog_base, catalog_tier, catalog_imported)
             VALUES (?, ?, ?, 1)
             ON CONFLICT(model) DO UPDATE SET
               catalog_base = excluded.catalog_base,
               catalog_tier = excluded.catalog_tier,
               catalog_imported = 1";
            &entry.model, serde_json::to_string(&entry.base)?, serde_json::to_string(&entry.tier)?
        )
        .await?;
    }
    execute!(&mut *tx, "INSERT INTO settings (key, value) VALUES ('prices_synced_at', ?), ('prices_sync_source', ?)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value";
        synced_at.to_string(), norm_source
    )
    .await?;
    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    state.reload_config().await?;
    Ok(PriceSyncReport { source: norm_source.to_string(), synced: entries.len(), observed_models: observed_models.len(), total_catalog_entries, synced_at })
}
