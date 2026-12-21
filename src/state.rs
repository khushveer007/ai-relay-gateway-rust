use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use serde_json::Value;
use sqlx::SqlitePool;
use tokio::sync::{broadcast, mpsc, Mutex};
use tokio_util::sync::CancellationToken;

use crate::config::AppConfig;
use crate::db::models::{now_ms, KeyStatePatch, LiveEvent, ProviderKey, RequestLogEntry};
use crate::db::{
    insert_request_logs_batch, load_config, lock_gateway_key_for_unknown_cost, persist_key_patch,
};
use crate::domain::runtime::RuntimeState;
use crate::security::WindowRateLimiter;
use crate::upstream::UpstreamClient;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<AppConfig>,
    pub db: SqlitePool,
    pub runtime: Arc<RuntimeState>,
    pub upstream: UpstreamClient,
    pub login_limiter: Arc<WindowRateLimiter>,
    pub admin_mutation_limiter: Arc<WindowRateLimiter>,
    pub gateway_rpm_limiter: Arc<WindowRateLimiter>,
    pub gateway_key_state_lock: Arc<Mutex<()>>,
    pub log_tx: mpsc::Sender<RequestLogEntry>,
    pub events_tx: broadcast::Sender<LiveEvent>,
    pub shutdown: CancellationToken,
}

impl AppState {
    pub async fn new(
        config: AppConfig,
        db: SqlitePool,
    ) -> Result<(Self, mpsc::Receiver<RequestLogEntry>)> {
        let snapshot = load_config(&db).await?;
        let runtime = Arc::new(RuntimeState::new(snapshot));
        let upstream = UpstreamClient::new(config.allow_private_upstreams)?;
        let (log_tx, log_rx) = mpsc::channel(2048);
        let (events_tx, _) = broadcast::channel(512);
        let state = Self {
            config: Arc::new(config),
            db,
            runtime,
            upstream,
            login_limiter: Arc::new(WindowRateLimiter::new(Duration::from_secs(15 * 60), 4096)),
            admin_mutation_limiter: Arc::new(WindowRateLimiter::new(Duration::from_secs(60), 4096)),
            gateway_rpm_limiter: Arc::new(WindowRateLimiter::new(Duration::from_secs(60), 8192)),
            gateway_key_state_lock: Arc::new(Mutex::new(())),
            log_tx,
            events_tx,
            shutdown: CancellationToken::new(),
        };
        Ok((state, log_rx))
    }

    /// Reload full configuration snapshot from SQLite into the lock-free `ArcSwap`.
    pub async fn reload_config(&self) -> Result<()> {
        let _guard = self.gateway_key_state_lock.lock().await;
        self.reload_config_with_lock_held().await
    }

    /// Reload configuration when the caller already holds `gateway_key_state_lock`.
    pub(crate) async fn reload_config_with_lock_held(&self) -> Result<()> {
        let next = load_config(&self.db).await?;
        self.runtime.replace_config(next);
        Ok(())
    }

    /// Apply a key state patch in memory and persist to SQLite atomically.
    pub async fn apply_key_patch(
        &self,
        key: &ProviderKey,
        patch: KeyStatePatch,
        force: bool,
    ) -> Result<bool> {
        let now = now_ms();
        let kr = self.runtime.key_runtime(key);
        let activate = patch.status == crate::db::models::KeyStatus::Active;

        if !force && !activate && !kr.apply_patch(&patch, now, false) {
            return Ok(false);
        }

        let persisted = persist_key_patch(&self.db, key.id, &patch, now, force).await?;
        if persisted {
            if activate || force {
                kr.apply_patch(&patch, now, force);
            }
            let _ = self.reload_config().await;
            self.emit_event(
                "key_status",
                serde_json::json!({
                    "key_id": key.id,
                    "provider_id": key.provider_id,
                    "status": patch.status,
                    "status_reason": patch.status_reason,
                    "status_code": patch.status_code,
                    "cooldown_until": patch.cooldown_until,
                }),
            );
        } else {
            // DB refused (protected status changed concurrently) -> sync from DB
            let _ = self.reload_config().await;
        }
        Ok(persisted)
    }

    /// Enqueue a request log entry for batched async persistence and broadcast live SSE event.
    pub fn enqueue_log(&self, entry: RequestLogEntry) {
        self.emit_event(
            "request_log",
            serde_json::to_value(&entry).unwrap_or(Value::Null),
        );
        if let Err(err) = self.log_tx.try_send(entry) {
            tracing::warn!("request log queue full or closed, dropping entry: {err}");
        }
    }

    /// Persist a completed request and apply its spend decision before returning to the client.
    pub async fn complete_request(&self, mut entry: RequestLogEntry) {
        self.persist_request_logs(std::slice::from_mut(&mut entry))
            .await;
        self.emit_event(
            "request_log",
            serde_json::to_value(&entry).unwrap_or(Value::Null),
        );
    }

    pub(crate) async fn persist_request_logs(&self, entries: &mut [RequestLogEntry]) {
        // Block a key with missing usage immediately, including when a stream
        // ends while a different request is writing to SQLite.
        for entry in entries.iter_mut().filter(|e| e.upstream_dispatched) {
            entry.unknown_upstream_cost |= entry.cost_nano_usd.is_none();
            if let Some(id) = entry.gateway_key_id.filter(|_| entry.unknown_upstream_cost) {
                self.runtime
                    .pending_unknown_costs
                    .insert(id, entry.request_id.clone());
            }
        }
        let _guard = self.gateway_key_state_lock.lock().await;
        for entry in entries.iter_mut().filter(|e| e.unknown_upstream_cost) {
            // An admin may already have acknowledged the lock while we waited.
            // Persist the known portion of the charge in either case.
            if let Some(id) = entry.gateway_key_id {
                entry.unknown_upstream_cost = self.runtime.pending_unknown_costs.contains_key(&id);
            }
        }
        match insert_request_logs_batch(&self.db, entries).await {
            Ok(updates) => {
                for update in updates {
                    self.runtime.apply_gateway_key_spend(update);
                }
                for entry in entries.iter().filter(|e| e.unknown_upstream_cost) {
                    if let Some(id) = entry.gateway_key_id {
                        self.runtime
                            .clear_pending_unknown_cost(id, &entry.request_id);
                    }
                }
            }
            Err(err) => {
                tracing::error!(error = %err, count = entries.len(), "failed to persist request logs and spend");
                for entry in entries.iter().filter(|entry| entry.upstream_dispatched) {
                    if let Some(id) = entry.gateway_key_id {
                        self.runtime
                            .pending_unknown_costs
                            .insert(id, entry.request_id.clone());
                        self.persist_unknown_cost(id, &entry.request_id).await;
                    }
                }
            }
        }
    }

    /// Caller holds gateway_key_state_lock. Keep the admission override on
    /// database failure so even a subsequent reload cannot reopen this key.
    pub(crate) async fn persist_unknown_cost(&self, id: i64, request_id: &str) {
        self.runtime.lock_gateway_key_for_unknown_cost(id);
        match lock_gateway_key_for_unknown_cost(&self.db, id).await {
            Ok(()) => self.runtime.clear_pending_unknown_cost(id, request_id),
            Err(err) => {
                tracing::error!(error = %err, gateway_key_id = id, "failed to persist unknown spend")
            }
        }
    }

    pub fn emit_event(&self, kind: &str, payload: Value) {
        let _ = self.events_tx.send(LiveEvent {
            kind: kind.to_string(),
            ts: now_ms(),
            payload,
        });
    }
}
