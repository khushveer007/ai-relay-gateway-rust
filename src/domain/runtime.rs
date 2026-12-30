use crate::db::models::{now_ms, ErrorAction, GatewayKeySpendUpdate, KeyStatePatch, KeyStatus, KeyStrategy, Provider, ProviderKey};
use crate::db::ConfigSnapshot;
use arc_swap::ArcSwap;
use dashmap::DashMap;
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

// shortcut: affinity is local to this process, persist it if conversations must survive restarts.
const RESPONSE_KEY_AFFINITY_TTL_MS: i64 = 24 * 60 * 60 * 1_000;
const RESPONSE_KEY_AFFINITY_CAPACITY: usize = 10_000;

/// Live concurrency-safe runtime state for a single upstream API key. Never held across network I/O; health updates use short synchronous RwLock scopes
/// and concurrency limits use lock-free atomics.
#[derive(Debug)]
pub struct KeyRuntime {
    pub in_flight: AtomicU32,
    health: RwLock<KeyHealth>,
}
fields! { #[derive(Debug, Clone)] KeyHealth {
    status: KeyStatus, status_reason: Option<String>, status_code: Option<i64>, status_changed_at: Option<i64>, cooldown_until: Option<i64>,
    next_recheck_at: Option<i64>,
}}
impl From<&ProviderKey> for KeyHealth {
    fn from(key: &ProviderKey) -> Self {
        Self {
            status: key.status,
            status_reason: key.status_reason.clone(),
            status_code: key.status_code,
            status_changed_at: key.status_changed_at,
            cooldown_until: key.cooldown_until,
            next_recheck_at: key.next_recheck_at,
        }
    }
}
/// Increment an in-flight counter only if a slot remains.
pub(crate) fn acquire_slot(counter: &AtomicU32, limit: u32) -> Option<()> {
    let mut current = counter.load(Ordering::Acquire);
    while current < limit {
        match counter.compare_exchange_weak(current, current + 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return Some(()),
            Err(actual) => current = actual,
        }
    }
    None
}
impl KeyRuntime {
    pub fn from_key(k: &ProviderKey) -> Self {
        Self { in_flight: AtomicU32::new(0), health: RwLock::new(k.into()) }
    }
    pub fn health(&self) -> KeyHealth {
        self.health.read().expect("key health lock").clone()
    }
    pub fn is_usable(&self, _now: i64) -> bool {
        let h = self.health.read().expect("key health lock");
        matches!(h.status, KeyStatus::Active | KeyStatus::RateLimited)
    }
    /// Apply a state transition atomically in memory, respecting protected statuses (`invalid`/`disabled`) unless forced.
    pub fn apply_patch(&self, patch: &KeyStatePatch, now: i64, force: bool) -> bool {
        let mut h = self.health.write().expect("key health lock");
        if !force && h.status.is_protected() {
            return false;
        }
        h.status = patch.status;
        h.status_reason = patch.status_reason.clone();
        h.status_code = patch.status_code;
        h.status_changed_at = Some(now);
        h.cooldown_until = patch.cooldown_until;
        h.next_recheck_at = patch.next_recheck_at;
        true
    }
    pub fn sync_from_db(&self, k: &ProviderKey) {
        *self.health.write().expect("key health lock") = k.into();
    }
    /// Try to acquire a per-key concurrency slot (0 = unlimited).
    pub fn try_acquire(self: &Arc<Self>, limit: u32) -> Option<KeyPermit> {
        if limit == 0 {
            self.in_flight.fetch_add(1, Ordering::AcqRel);
        } else {
            acquire_slot(&self.in_flight, limit)?;
        }
        Some(KeyPermit { runtime: Arc::clone(self) })
    }
}
/// RAII concurrency guard that decrements `in_flight` automatically on drop (including cancellation/panic).
#[derive(Debug)]
pub struct KeyPermit {
    runtime: Arc<KeyRuntime>,
}
impl Drop for KeyPermit {
    fn drop(&mut self) {
        self.runtime.in_flight.fetch_sub(1, Ordering::AcqRel);
    }
}
/// Circuit breaker states per provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CircuitState {
    #[default]
    Closed,
    Open,
    HalfOpen,
}
fields! { #[derive(Debug, Clone, Serialize, Default)] ProviderCircuitSnapshot {
    provider_id: i64, state: CircuitState, consecutive_failures: u32, open_until_ms: Option<i64>, total_successes: u64, total_failures: u64,
    ewma_ttfb_ms: f64, last_error: Option<String>,
}}
#[derive(Debug, Default)]
pub struct ProviderCircuit {
    inner: RwLock<CircuitInner>,
}
#[derive(Debug, Default)]
struct CircuitInner {
    stats: ProviderCircuitSnapshot,
    probing: bool,
}
impl CircuitInner {
    fn available(&self, now: i64) -> bool {
        match self.stats.state {
            CircuitState::Closed => true,
            CircuitState::Open => self.stats.open_until_ms.unwrap_or(0) <= now,
            CircuitState::HalfOpen => !self.probing,
        }
    }
    fn close(&mut self) {
        self.stats.state = CircuitState::Closed;
        self.stats.open_until_ms = None;
        self.probing = false;
    }
    fn reset(&mut self) {
        self.close();
        self.stats.consecutive_failures = 0;
        self.stats.last_error = None;
    }
}

/// An unsettled half-open permit releases the probe slot on drop, including early exits and client disconnects.
#[derive(Debug)]
pub struct CircuitPermit {
    circuit: Arc<ProviderCircuit>,
    release_on_drop: bool,
}
impl CircuitPermit {
    pub fn record_success(mut self, ttfb_ms: f64) {
        self.release_on_drop = false;
        self.circuit.record_success(ttfb_ms);
    }
    pub fn record_upstream_failure(mut self, threshold: u32, cooldown_s: i64, reason: &str, now: i64) {
        self.release_on_drop = false;
        self.circuit.record_upstream_failure(threshold, cooldown_s, reason, now);
    }
}
impl Drop for CircuitPermit {
    fn drop(&mut self) {
        if self.release_on_drop {
            self.circuit.release_half_open_probe();
        }
    }
}
impl ProviderCircuit {
    /// Acquire a circuit permit if a request is allowed to attempt this provider.
    pub fn acquire_permit(self: &Arc<Self>, now: i64) -> Option<CircuitPermit> {
        let mut inner = self.inner.write().expect("circuit lock");
        if !inner.available(now) {
            return None;
        }
        let probe = inner.stats.state != CircuitState::Closed;
        if probe {
            inner.stats.state = CircuitState::HalfOpen;
            inner.probing = true;
        }
        Some(CircuitPermit { circuit: self.clone(), release_on_drop: probe })
    }
    /// Read-only check for whether this circuit currently allows a new attempt.
    pub fn can_attempt_now(&self, now: i64) -> bool {
        self.inner.read().expect("circuit lock").available(now)
    }
    /// Disabling the breaker leaves observed failure counters intact.
    pub fn close_if_disabled(&self) {
        self.inner.write().expect("circuit lock").close();
    }
    fn release_half_open_probe(&self) {
        let mut inner = self.inner.write().expect("circuit lock");
        if inner.stats.state == CircuitState::HalfOpen {
            inner.probing = false;
        }
    }
    pub fn record_success(&self, ttfb_ms: f64) {
        let mut inner = self.inner.write().expect("circuit lock");
        inner.reset();
        let stats = &mut inner.stats;
        stats.total_successes = stats.total_successes.saturating_add(1);
        if ttfb_ms > 0.0 {
            let old = stats.ewma_ttfb_ms;
            stats.ewma_ttfb_ms = if old == 0.0 { ttfb_ms } else { 0.25 * ttfb_ms + 0.75 * old };
        }
    }
    pub fn record_upstream_failure(&self, threshold: u32, cooldown_s: i64, reason: &str, now: i64) {
        let mut inner = self.inner.write().expect("circuit lock");
        inner.probing = false;
        let stats = &mut inner.stats;
        stats.consecutive_failures = stats.consecutive_failures.saturating_add(1);
        stats.total_failures = stats.total_failures.saturating_add(1);
        stats.last_error = Some(reason.chars().take(240).collect());
        if threshold == 0 {
            inner.close();
        } else if stats.state == CircuitState::HalfOpen || stats.consecutive_failures >= threshold {
            stats.state = CircuitState::Open;
            stats.open_until_ms = Some(now + cooldown_s.max(5) * 1000);
        }
    }
    pub fn reset(&self) {
        self.inner.write().expect("circuit lock").reset();
    }
    pub fn snapshot(&self, provider_id: i64, now: i64) -> ProviderCircuitSnapshot {
        let mut stats = self.inner.read().expect("circuit lock").stats.clone();
        if stats.state == CircuitState::Open && stats.open_until_ms.unwrap_or(0) <= now {
            stats.state = CircuitState::HalfOpen;
        }
        stats.provider_id = provider_id;
        stats.ewma_ttfb_ms = (stats.ewma_ttfb_ms * 10.0).round() / 10.0;
        stats
    }
}

/// Token-bucket retry budget that prevents retry storms during widespread provider outages.
/// Allows a baseline burst (e.g. 20 retries/minute) plus a percentage of normal traffic.
#[derive(Debug)]
pub struct RetryBudget {
    tokens: AtomicI64,
    last_refill_ms: AtomicI64,
    max_tokens: i64,
}
impl RetryBudget {
    pub fn new(max_burst: i64) -> Self {
        let cap = max_burst.max(10) * 100; // scaled by 100 for fractional percentage accounting
        Self { tokens: AtomicI64::new(cap), last_refill_ms: AtomicI64::new(now_ms()), max_tokens: cap }
    }
    /// Deposit budget credits on every incoming request (`budget_percent` of 100).
    pub fn deposit_request(&self, budget_percent: i64) {
        self.refill_time();
        self.credit(budget_percent.clamp(1, 100));
    }
    fn credit(&self, credit: i64) {
        let mut cur = self.tokens.load(Ordering::Relaxed);
        loop {
            let next = (cur + credit).min(self.max_tokens);
            match self.tokens.compare_exchange_weak(cur, next, Ordering::AcqRel, Ordering::Relaxed) {
                Ok(_) => break,
                Err(actual) => cur = actual,
            }
        }
    }
    /// Consume 1 retry token (= 100 scaled units). Returns `false` if retry budget is exhausted.
    pub fn try_consume_retry(&self) -> bool {
        self.refill_time();
        let mut cur = self.tokens.load(Ordering::Acquire);
        loop {
            if cur < 100 {
                return false;
            }
            match self.tokens.compare_exchange_weak(cur, cur - 100, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => return true,
                Err(actual) => cur = actual,
            }
        }
    }
    fn refill_time(&self) {
        let now = now_ms();
        let prev = self.last_refill_ms.load(Ordering::Relaxed);
        let elapsed_ms = now.saturating_sub(prev);
        if elapsed_ms >= 3_000 && self.last_refill_ms.compare_exchange(prev, now, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            // Passive recovery: ~20 retries/min (1 retry per 3s) so low-traffic systems always recover
            self.credit((elapsed_ms / 3_000) * 100);
        }
    }
}
/// Shared concurrency-safe runtime state across all proxy, admin, and background tasks.
pub struct RuntimeState {
    pub config: ArcSwap<ConfigSnapshot>,
    pub key_runtimes: DashMap<i64, Arc<KeyRuntime>>,
    pub rr_cursors: DashMap<i64, AtomicUsize>,
    pub circuits: DashMap<i64, Arc<ProviderCircuit>>,
    pub gateway_in_flight: DashMap<i64, Arc<AtomicU32>>,
    // Response/item IDs are hashed before storage so encrypted-context routing never retains conversation content.
    response_key_affinity: DashMap<String, ResponseKeyAffinityEntry>,
    response_key_affinity_order: Mutex<VecDeque<String>>,
    // Requests with unresolved spend block admission while awaiting a durable decision.
    // The request id lets an admin acknowledge the observed cancellation without clearing a newer one that arrived while the transaction was running.
    pub(crate) pending_unknown_costs: DashMap<i64, String>,
    pub retry_budget: RetryBudget,
    pub total_requests: AtomicU64,
    pub started_at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResponseKeyAffinity {
    pub provider_id: i64,
    pub key_id: i64,
}
#[derive(Debug, Clone, Copy)]
struct ResponseKeyAffinityEntry {
    gateway_key_id: i64,
    affinity: ResponseKeyAffinity,
    expires_at_ms: i64,
}

impl RuntimeState {
    pub fn new(initial: ConfigSnapshot) -> Self {
        let key_runtimes = initial.keys_by_provider.values().flatten().map(|k| (k.id, Arc::new(KeyRuntime::from_key(k)))).collect();
        let circuits = initial.providers.keys().map(|&id| (id, Arc::default())).collect();
        Self {
            config: ArcSwap::from_pointee(initial),
            key_runtimes,
            rr_cursors: DashMap::new(),
            circuits,
            gateway_in_flight: DashMap::new(),
            response_key_affinity: DashMap::new(),
            response_key_affinity_order: Mutex::new(VecDeque::new()),
            pending_unknown_costs: DashMap::new(),
            retry_budget: RetryBudget::new(40),
            total_requests: AtomicU64::new(0),
            started_at: Instant::now(),
        }
    }
    /// Replace the config snapshot and synchronize live `KeyRuntime` & `ProviderCircuit` maps.
    pub fn replace_config(&self, next: ConfigSnapshot) {
        let mut live_key_ids = std::collections::HashSet::new();
        for k in next.keys_by_provider.values().flatten() {
            live_key_ids.insert(k.id);
            self.key_runtimes.entry(k.id).and_modify(|rt| rt.sync_from_db(k)).or_insert_with(|| Arc::new(KeyRuntime::from_key(k)));
        }
        self.key_runtimes.retain(|id, _| live_key_ids.contains(id));
        for (&pid, provider) in &next.providers {
            let circuit = self.provider_circuit(pid);
            if provider.cb_failure_threshold <= 0 {
                circuit.close_if_disabled();
            }
        }
        self.circuits.retain(|pid, _| next.providers.contains_key(pid));
        self.config.store(Arc::new(next));
    }
    /// Publication is serialized with config reloads by gateway_key_state_lock.
    pub fn apply_gateway_key_spend(&self, update: GatewayKeySpendUpdate) {
        let config = self.config.load();
        let Some(mut key) = config.gateway_keys.by_id.get_mut(&update.gateway_key_id) else { return };
        key.spend_total_nano_usd = update.spend_total_nano_usd;
        key.enabled = update.disabled_reason.is_none();
        key.disabled_reason = update.disabled_reason.map(str::to_owned);
    }
    /// Lock a capped key if its completed request could not be written to durable spend accounting.
    pub fn lock_gateway_key_for_unknown_cost(&self, gateway_key_id: i64) {
        let config = self.config.load();
        let Some(mut key) = config.gateway_keys.by_id.get_mut(&gateway_key_id) else { return };
        if key.spend_limit_nano_usd.is_some() && key.disabled_reason.as_deref() != Some("manual") {
            key.enabled = false;
            key.disabled_reason = Some("unknown_cost".to_string());
        }
    }
    pub(crate) fn clear_pending_unknown_cost(&self, id: i64, request_id: &str) {
        self.pending_unknown_costs.remove_if(&id, |_, pending| pending == request_id);
    }
    pub fn key_runtime(&self, key: &ProviderKey) -> Arc<KeyRuntime> {
        self.key_runtimes.entry(key.id).or_insert_with(|| Arc::new(KeyRuntime::from_key(key))).clone()
    }
    pub fn provider_circuit(&self, provider_id: i64) -> Arc<ProviderCircuit> {
        self.circuits.entry(provider_id).or_default().clone()
    }
    pub fn response_key_affinity(&self, gateway_key_id: i64, context_ids: &[String], now: i64) -> Option<ResponseKeyAffinity> {
        let mut affinity = None;
        let mut encrypted_affinity = None;
        for context_id in context_ids {
            let id_hash = crate::crypto::sha256_hex(&format!("gateway:{gateway_key_id}:responses:{context_id}"));
            let Some(entry) = self.response_key_affinity.get(&id_hash) else { continue };
            if entry.gateway_key_id == gateway_key_id && entry.expires_at_ms > now {
                if context_id.starts_with("encrypted_sha256:") {
                    encrypted_affinity = Some(entry.affinity);
                } else {
                    affinity = Some(entry.affinity);
                }
            } else {
                let expires_at_ms = entry.expires_at_ms;
                let expired_affinity = entry.affinity;
                drop(entry);
                let mut order = self.response_key_affinity_order.lock().expect("response affinity order lock");
                if self.response_key_affinity.remove_if(&id_hash, |_, current| current.expires_at_ms == expires_at_ms && current.affinity == expired_affinity).is_some() {
                    order.retain(|stored| stored != &id_hash);
                }
            }
        }
        encrypted_affinity.or(affinity)
    }
    pub fn remember_response_key(&self, gateway_key_id: i64, context_id: &str, provider_id: i64, key_id: i64, now: i64) {
        if context_id.is_empty() {
            return;
        }
        let id_hash = crate::crypto::sha256_hex(&format!("gateway:{gateway_key_id}:responses:{context_id}"));
        let entry = ResponseKeyAffinityEntry {
            gateway_key_id,
            affinity: ResponseKeyAffinity { provider_id, key_id },
            expires_at_ms: now.saturating_add(RESPONSE_KEY_AFFINITY_TTL_MS),
        };
        let mut order = self.response_key_affinity_order.lock().expect("response affinity order lock");
        if let Some(mut current) = self.response_key_affinity.get_mut(&id_hash) {
            if current.affinity == entry.affinity && current.expires_at_ms > now {
                return;
            }
            *current = entry;
            drop(current);
            order.retain(|stored| stored != &id_hash);
            order.push_back(id_hash);
            return;
        }
        while order.len() >= RESPONSE_KEY_AFFINITY_CAPACITY {
            if let Some(old_id) = order.pop_front() {
                self.response_key_affinity.remove(&old_id);
            }
        }
        self.response_key_affinity.insert(id_hash.clone(), entry);
        order.push_back(id_hash);
    }
    /// Order usable keys for a provider according to its strategy (`sequential`, `round_robin`, `weighted`).
    pub fn select_keys(&self, provider: &Provider, keys: &[ProviderKey], now: i64) -> Vec<ProviderKey> {
        let mut usable: Vec<ProviderKey> = keys.iter().filter(|k| self.key_runtime(k).is_usable(now)).cloned().collect();
        usable.sort_by_key(|k| (k.priority, k.id));
        if usable.len() < 2 || provider.key_strategy == KeyStrategy::Sequential {
            return usable;
        }
        let cursor = self.rr_cursors.entry(provider.id).or_default().fetch_add(1, Ordering::Relaxed);
        let index = if provider.key_strategy == KeyStrategy::RoundRobin {
            cursor % usable.len()
        } else {
            let weight = |k: &ProviderKey| k.weight.max(1) as usize;
            let slot = cursor % usable.iter().map(weight).sum::<usize>().max(1);
            let mut end = 0;
            usable
                .iter()
                .position(|key| {
                    end += weight(key);
                    slot < end
                })
                .unwrap_or(0)
        };
        usable.rotate_left(index);
        usable
    }
}

/// Translate a classified error action into a `KeyStatePatch` (or `None` when key is not penalized).
pub fn patch_for_action(provider: &Provider, action: ErrorAction, reason: &str, _cooldown_s: Option<i64>, status: u16, now: i64) -> Option<KeyStatePatch> {
    let mut patch = KeyStatePatch::active();
    match action {
        ErrorAction::Exhausted if !super::error_rules::is_per_request_balance_shortfall(reason) => {
            patch.status = KeyStatus::Exhausted;
            if provider.recheck_mode != crate::db::models::RecheckMode::Manual {
                patch.next_recheck_at = Some(now + (provider.recheck_hours * 3_600_000.0) as i64);
            }
        }
        ErrorAction::InvalidKey => {
            patch.status = KeyStatus::Invalid;
            patch.status_code = (status > 0).then_some(status as i64);
        }
        _ => return None,
    }
    patch.status_reason = Some(reason.chars().take(300).collect());
    Some(patch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::models::{BalanceMode, WireFormat};
    use std::collections::HashMap;
    fn make_provider(strategy: KeyStrategy) -> Provider {
        Provider {
            id: 1,
            name: "p1".into(),
            provider_type: "relay".into(),
            base_url: "https://example.com".into(),
            formats: vec![WireFormat::OpenAiChat],
            key_strategy: strategy,
            balance_mode: BalanceMode::None,
            balance_divisor: 1.0,
            recheck_hours: 6.0,
            parse_usage: true,
            supports_streaming: true,
            timeout_ms: 30_000,
            stream_idle_timeout_ms: 60_000,
            cb_failure_threshold: 3,
            cb_cooldown_s: 30,
            enabled: true,
            health_status: "healthy".into(),
            ..Default::default()
        }
    }
    fn make_key(id: i64, priority: i64, weight: i64) -> ProviderKey {
        ProviderKey { id, provider_id: 1, alias: format!("k{id}"), key_enc: "enc".into(), key_version: 1, key_hint: "sk-1".into(), priority, weight, ..Default::default() }
    }
    #[test]
    fn round_robin_and_weighted_selection() {
        let keys = vec![make_key(1, 0, 3), make_key(2, 1, 1)];
        let snap = ConfigSnapshot { version: 1, keys_by_provider: HashMap::from([(1, keys.clone())]), ..Default::default() };
        let rt = RuntimeState::new(snap);
        let p_rr = make_provider(KeyStrategy::RoundRobin);
        let first = rt.select_keys(&p_rr, &keys, 100)[0].id;
        let second = rt.select_keys(&p_rr, &keys, 100)[0].id;
        assert_ne!(first, second);
        let p_w = make_provider(KeyStrategy::Weighted);
        let mut counts = HashMap::new();
        for _ in 0..40 {
            let chosen = rt.select_keys(&p_w, &keys, 100)[0].id;
            *counts.entry(chosen).or_insert(0) += 1;
        }
        assert_eq!(counts[&1], 30);
        assert_eq!(counts[&2], 10);
    }
    #[test]
    fn response_key_affinity_is_gateway_scoped_and_expires() {
        let runtime = RuntimeState::new(ConfigSnapshot::default());
        let context_ids = vec!["response_id:resp_1".to_string()];
        runtime.remember_response_key(7, "response_id:resp_1", 3, 11, 100);
        assert_eq!(runtime.response_key_affinity(7, &context_ids, 100), Some(ResponseKeyAffinity { provider_id: 3, key_id: 11 }));
        assert_eq!(runtime.response_key_affinity(8, &context_ids, 100), None);
        assert_eq!(runtime.response_key_affinity(7, &context_ids, 100 + RESPONSE_KEY_AFFINITY_TTL_MS), None);
    }
    #[test]
    fn response_key_affinity_evicts_oldest_and_preserves_a_recent_id() {
        let runtime = RuntimeState::new(ConfigSnapshot::default());
        for i in 0..=RESPONSE_KEY_AFFINITY_CAPACITY {
            runtime.remember_response_key(7, &format!("response_id:{i}"), 3, 11, 100);
        }
        assert_eq!(runtime.response_key_affinity.len(), RESPONSE_KEY_AFFINITY_CAPACITY);
        assert_eq!(runtime.response_key_affinity(7, &["response_id:0".into()], 100), None);
        assert!(runtime.response_key_affinity(7, &["response_id:1".into()], 100).is_some());
    }
    #[test]
    fn encrypted_response_context_takes_precedence_over_item_ids() {
        let runtime = RuntimeState::new(ConfigSnapshot::default());
        runtime.remember_response_key(7, "item_id:item_0", 3, 11, 100);
        runtime.remember_response_key(7, "encrypted_sha256:ciphertext-hash", 3, 12, 100);
        let context_ids = vec!["encrypted_sha256:ciphertext-hash".to_string(), "item_id:item_0".to_string()];
        assert_eq!(runtime.response_key_affinity(7, &context_ids, 100), Some(ResponseKeyAffinity { provider_id: 3, key_id: 12 }));
    }
    #[test]
    fn key_permit_enforces_concurrency_and_releases_on_drop() {
        let key = make_key(1, 0, 1);
        let kr = Arc::new(KeyRuntime::from_key(&key));
        let p1 = kr.try_acquire(2).unwrap();
        let p2 = kr.try_acquire(2).unwrap();
        assert!(kr.try_acquire(2).is_none());
        drop(p1);
        let p3 = kr.try_acquire(2);
        assert!(p3.is_some());
        drop(p2);
        drop(p3);
        assert_eq!(kr.in_flight.load(Ordering::Acquire), 0);
    }
    #[test]
    fn circuit_breaker_opens_and_recovers() {
        let cb = Arc::new(ProviderCircuit::default());
        let p = cb.acquire_permit(1000).unwrap();
        p.record_upstream_failure(2, 10, "502", 1000);
        let p = cb.acquire_permit(1000).unwrap();
        p.record_upstream_failure(2, 10, "502", 1000);
        assert!(cb.acquire_permit(5000).is_none());
        // Cooldown expired -> HalfOpen probe allowed
        let probe = cb.acquire_permit(12_000).unwrap();
        // Second concurrent probe blocked while first is in flight
        assert!(cb.acquire_permit(12_000).is_none());
        probe.record_success(45.0);
        assert!(cb.acquire_permit(12_500).is_some());
    }
    #[test]
    fn circuit_breaker_releases_half_open_probe_when_dropped_unsettled() {
        let cb = Arc::new(ProviderCircuit::default());
        cb.acquire_permit(1000).unwrap().record_upstream_failure(1, 10, "timeout", 1000);
        assert!(cb.acquire_permit(5000).is_none());
        // First HalfOpen probe is dropped (e.g. client disconnect or 4xx ClientError)
        {
            let _aborted_probe = cb.acquire_permit(12_000).unwrap();
            assert!(cb.acquire_permit(12_000).is_none());
        }
        // Probe slot must be released so a subsequent request can probe and recover
        let next_probe = cb.acquire_permit(12_100).expect("probe slot released");
        next_probe.record_success(20.0);
        assert!(cb.acquire_permit(12_200).is_some());
    }
    #[test]
    fn circuit_breaker_disabled_when_threshold_is_zero() {
        let cb = Arc::new(ProviderCircuit::default());
        for i in 0..10 {
            let permit = cb.acquire_permit(1000 + i).expect("never isolated");
            permit.record_upstream_failure(0, 60, "502 bad gateway", 1000 + i);
        }
        let snap = cb.snapshot(1, 2000);
        assert_eq!(snap.state, CircuitState::Closed);
        assert_eq!(snap.open_until_ms, None);
        assert_eq!(snap.consecutive_failures, 10);
        assert_eq!(snap.total_failures, 10);
        assert!(cb.can_attempt_now(2000));
        assert!(cb.acquire_permit(2000).is_some());
        // Re-opening explicitly then disabling closes immediately while keeping counters.
        cb.acquire_permit(2000).unwrap().record_upstream_failure(1, 60, "503", 2000);
        assert_eq!(cb.snapshot(1, 2500).state, CircuitState::Open);
        assert!(!cb.can_attempt_now(2500));
        cb.close_if_disabled();
        let closed = cb.snapshot(1, 2500);
        assert_eq!(closed.state, CircuitState::Closed);
        assert_eq!(closed.open_until_ms, None);
        assert_eq!(closed.total_failures, 11);
        assert!(cb.can_attempt_now(2500));
    }
}
