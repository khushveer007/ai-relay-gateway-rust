use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use serde_json::Value;
use sqlx::SqlitePool;
use tokio::sync::{broadcast, mpsc};
use tokio_util::sync::CancellationToken;

use crate::config::AppConfig;
use crate::db::models::{now_ms, KeyStatePatch, LiveEvent, ProviderKey, RequestLogEntry};
use crate::db::{load_config, persist_key_patch};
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
            log_tx,
            events_tx,
            shutdown: CancellationToken::new(),
        };
        Ok((state, log_rx))
    }

    /// Reload full configuration snapshot from SQLite into the lock-free `ArcSwap`.
    pub async fn reload_config(&self) -> Result<()> {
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

    pub fn emit_event(&self, kind: &str, payload: Value) {
        let _ = self.events_tx.send(LiveEvent {
            kind: kind.to_string(),
            ts: now_ms(),
            payload,
        });
    }
}
