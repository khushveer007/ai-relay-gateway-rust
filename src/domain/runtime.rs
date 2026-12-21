use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Instant;

use arc_swap::ArcSwap;
use dashmap::DashMap;
use serde::Serialize;

use crate::db::models::{
    now_ms, ErrorAction, GatewayKeySpendUpdate, KeyStatePatch, KeyStatus, KeyStrategy, Provider,
    ProviderKey,
};
use crate::db::ConfigSnapshot;

/// Live concurrency-safe runtime state for a single upstream API key.
/// Never held across network I/O; health updates use short synchronous RwLock scopes
/// and concurrency limits use lock-free atomics.
#[derive(Debug)]
pub struct KeyRuntime {
    pub in_flight: AtomicU32,
    health: RwLock<KeyHealth>,
}

#[derive(Debug, Clone)]
pub struct KeyHealth {
    pub status: KeyStatus,
    pub status_reason: Option<String>,
    pub status_code: Option<i64>,
    pub status_changed_at: Option<i64>,
    pub cooldown_until: Option<i64>,
    pub next_recheck_at: Option<i64>,
}

impl KeyRuntime {
    pub fn from_key(k: &ProviderKey) -> Self {
        Self {
            in_flight: AtomicU32::new(0),
            health: RwLock::new(KeyHealth {
                status: k.status,
                status_reason: k.status_reason.clone(),
                status_code: k.status_code,
                status_changed_at: k.status_changed_at,
                cooldown_until: k.cooldown_until,
                next_recheck_at: k.next_recheck_at,
            }),
        }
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
        let mut h = self.health.write().expect("key health lock");
        h.status = k.status;
        h.status_reason = k.status_reason.clone();
        h.status_code = k.status_code;
        h.status_changed_at = k.status_changed_at;
        h.cooldown_until = k.cooldown_until;
        h.next_recheck_at = k.next_recheck_at;
    }

    /// Try to acquire a per-key concurrency slot (0 = unlimited).
    pub fn try_acquire(self: &Arc<Self>, limit: u32) -> Option<KeyPermit> {
        if limit == 0 {
            self.in_flight.fetch_add(1, Ordering::AcqRel);
            return Some(KeyPermit {
                runtime: Arc::clone(self),
            });
        }
        let mut cur = self.in_flight.load(Ordering::Acquire);
        loop {
            if cur >= limit {
                return None;
            }
            match self.in_flight.compare_exchange_weak(
                cur,
                cur + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    return Some(KeyPermit {
                        runtime: Arc::clone(self),
                    });
                }
                Err(actual) => cur = actual,
            }
        }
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CircuitState {
    Closed,
    Open,
    HalfOpen,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderCircuitSnapshot {
    pub provider_id: i64,
    pub state: CircuitState,
    pub consecutive_failures: u32,
    pub open_until_ms: Option<i64>,
    pub total_successes: u64,
    pub total_failures: u64,
    pub ewma_ttfb_ms: f64,
    pub last_error: Option<String>,
}

#[derive(Debug)]
pub struct ProviderCircuit {
    inner: RwLock<CircuitInner>,
}

#[derive(Debug)]
struct CircuitInner {
    state: CircuitState,
    consecutive_failures: u32,
    open_until_ms: Option<i64>,
    half_open_probe_in_flight: bool,
    total_successes: u64,
    total_failures: u64,
    ewma_ttfb_ms: f64,
    last_error: Option<String>,
}

impl Default for ProviderCircuit {
    fn default() -> Self {
        Self {
            inner: RwLock::new(CircuitInner {
                state: CircuitState::Closed,
                consecutive_failures: 0,
                open_until_ms: None,
                half_open_probe_in_flight: false,
                total_successes: 0,
                total_failures: 0,
                ewma_ttfb_ms: 0.0,
                last_error: None,
            }),
        }
    }
}

/// RAII permit for a provider circuit breaker attempt.
/// If a `HalfOpen` probe is aborted before recording success or upstream failure
/// (e.g. client disconnect, 4xx `ClientError`, key cooldown, or early return),
/// dropping this permit automatically releases the probe slot so the circuit
/// cannot get permanently stuck in `HalfOpen`.
#[derive(Debug)]
pub struct CircuitPermit {
    circuit: Arc<ProviderCircuit>,
    is_half_open_probe: bool,
    settled: bool,
}

impl CircuitPermit {
    pub fn record_success(mut self, ttfb_ms: f64) {
        self.settled = true;
        self.circuit.record_success(ttfb_ms);
    }

    pub fn record_upstream_failure(
        mut self,
        threshold: u32,
        cooldown_s: i64,
        reason: &str,
        now: i64,
    ) {
        self.settled = true;
        self.circuit
            .record_upstream_failure(threshold, cooldown_s, reason, now);
    }
}

impl Drop for CircuitPermit {
    fn drop(&mut self) {
        if self.is_half_open_probe && !self.settled {
            self.circuit.release_half_open_probe();
        }
    }
}

impl ProviderCircuit {
    /// Acquire a circuit permit if a request is allowed to attempt this provider.
    pub fn acquire_permit(self: &Arc<Self>, now: i64) -> Option<CircuitPermit> {
        let mut inner = self.inner.write().expect("circuit lock");
        match inner.state {
            CircuitState::Closed => Some(CircuitPermit {
                circuit: Arc::clone(self),
                is_half_open_probe: false,
                settled: false,
            }),
            CircuitState::Open => {
                if inner.open_until_ms.unwrap_or(0) <= now {
                    inner.state = CircuitState::HalfOpen;
                    inner.half_open_probe_in_flight = true;
                    Some(CircuitPermit {
                        circuit: Arc::clone(self),
                        is_half_open_probe: true,
                        settled: false,
                    })
                } else {
                    None
                }
            }
            CircuitState::HalfOpen => {
                if !inner.half_open_probe_in_flight {
                    inner.half_open_probe_in_flight = true;
                    Some(CircuitPermit {
                        circuit: Arc::clone(self),
                        is_half_open_probe: true,
                        settled: false,
                    })
                } else {
                    None
                }
            }
        }
    }

    /// Read-only check for whether this circuit currently allows a new attempt.
    pub fn can_attempt_now(&self, now: i64) -> bool {
        let inner = self.inner.read().expect("circuit lock");
        match inner.state {
            CircuitState::Closed => true,
            CircuitState::Open => inner.open_until_ms.unwrap_or(0) <= now,
            CircuitState::HalfOpen => !inner.half_open_probe_in_flight,
        }
    }

    /// Ensure an isolated circuit closes immediately when circuit breaking is disabled (`threshold == 0`).
    pub fn close_if_disabled(&self) {
        let mut inner = self.inner.write().expect("circuit lock");
        inner.state = CircuitState::Closed;
        inner.open_until_ms = None;
        inner.half_open_probe_in_flight = false;
    }

    fn release_half_open_probe(&self) {
        let mut inner = self.inner.write().expect("circuit lock");
        if inner.state == CircuitState::HalfOpen {
            inner.half_open_probe_in_flight = false;
        }
    }

    pub fn record_success(&self, ttfb_ms: f64) {
        let mut inner = self.inner.write().expect("circuit lock");
        inner.state = CircuitState::Closed;
        inner.consecutive_failures = 0;
        inner.open_until_ms = None;
        inner.half_open_probe_in_flight = false;
        inner.total_successes = inner.total_successes.saturating_add(1);
        inner.last_error = None;
        if ttfb_ms > 0.0 {
            if inner.ewma_ttfb_ms == 0.0 {
                inner.ewma_ttfb_ms = ttfb_ms;
            } else {
                inner.ewma_ttfb_ms = 0.25 * ttfb_ms + 0.75 * inner.ewma_ttfb_ms;
            }
        }
    }

    pub fn record_upstream_failure(&self, threshold: u32, cooldown_s: i64, reason: &str, now: i64) {
        let mut inner = self.inner.write().expect("circuit lock");
        inner.consecutive_failures = inner.consecutive_failures.saturating_add(1);
        inner.total_failures = inner.total_failures.saturating_add(1);
        inner.half_open_probe_in_flight = false;
        inner.last_error = Some(reason.chars().take(240).collect());

        if threshold == 0 {
            inner.state = CircuitState::Closed;
            inner.open_until_ms = None;
            return;
        }
        if inner.state == CircuitState::HalfOpen || inner.consecutive_failures >= threshold {
            inner.state = CircuitState::Open;
            inner.open_until_ms = Some(now + cooldown_s.max(5) * 1000);
        }
    }

    pub fn reset(&self) {
        let mut inner = self.inner.write().expect("circuit lock");
        inner.state = CircuitState::Closed;
        inner.consecutive_failures = 0;
        inner.open_until_ms = None;
        inner.half_open_probe_in_flight = false;
        inner.last_error = None;
    }

    pub fn snapshot(&self, provider_id: i64, now: i64) -> ProviderCircuitSnapshot {
        let inner = self.inner.read().expect("circuit lock");
        let state = if inner.state == CircuitState::Open && inner.open_until_ms.unwrap_or(0) <= now
        {
            CircuitState::HalfOpen
        } else {
            inner.state
        };
        ProviderCircuitSnapshot {
            provider_id,
            state,
            consecutive_failures: inner.consecutive_failures,
            open_until_ms: inner.open_until_ms,
            total_successes: inner.total_successes,
            total_failures: inner.total_failures,
            ewma_ttfb_ms: (inner.ewma_ttfb_ms * 10.0).round() / 10.0,
            last_error: inner.last_error.clone(),
        }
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
        Self {
            tokens: AtomicI64::new(cap),
            last_refill_ms: AtomicI64::new(now_ms()),
            max_tokens: cap,
        }
    }

    /// Deposit budget credits on every incoming request (`budget_percent` of 100).
    pub fn deposit_request(&self, budget_percent: i64) {
        self.refill_time();
        let credit = budget_percent.clamp(1, 100);
        let mut cur = self.tokens.load(Ordering::Relaxed);
        loop {
            let next = (cur + credit).min(self.max_tokens);
            match self
                .tokens
                .compare_exchange_weak(cur, next, Ordering::AcqRel, Ordering::Relaxed)
            {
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
            match self.tokens.compare_exchange_weak(
                cur,
                cur - 100,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return true,
                Err(actual) => cur = actual,
            }
        }
    }

    fn refill_time(&self) {
        let now = now_ms();
        let prev = self.last_refill_ms.load(Ordering::Relaxed);
        let elapsed_ms = now.saturating_sub(prev);
        if elapsed_ms >= 3_000
            && self
                .last_refill_ms
                .compare_exchange(prev, now, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
        {
            // Passive recovery: ~20 retries/min (1 retry per 3s) so low-traffic systems always recover
            let add = (elapsed_ms / 3_000) * 100;
            let mut cur = self.tokens.load(Ordering::Relaxed);
            loop {
                let next = (cur + add).min(self.max_tokens);
                match self.tokens.compare_exchange_weak(
                    cur,
                    next,
                    Ordering::AcqRel,
                    Ordering::Relaxed,
                ) {
                    Ok(_) => break,
                    Err(actual) => cur = actual,
                }
            }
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
    // Only cancelled requests awaiting a durable decision need an admission override.
    // The request id lets an admin acknowledge the observed cancellation without
    // clearing a newer one that arrived while the transaction was running.
    pub(crate) pending_unknown_costs: DashMap<i64, String>,
    pub retry_budget: RetryBudget,
    pub total_requests: AtomicU64,
    pub started_at: Instant,
}

impl RuntimeState {
    pub fn new(initial: ConfigSnapshot) -> Self {
        let key_runtimes = DashMap::new();
        for keys in initial.keys_by_provider.values() {
            for k in keys {
                key_runtimes.insert(k.id, Arc::new(KeyRuntime::from_key(k)));
            }
        }
        let circuits = DashMap::new();
        for &pid in initial.providers.keys() {
            circuits.insert(pid, Arc::new(ProviderCircuit::default()));
        }
        Self {
            config: ArcSwap::from_pointee(initial),
            key_runtimes,
            rr_cursors: DashMap::new(),
            circuits,
            gateway_in_flight: DashMap::new(),
            pending_unknown_costs: DashMap::new(),
            retry_budget: RetryBudget::new(40),
            total_requests: AtomicU64::new(0),
            started_at: Instant::now(),
        }
    }

    /// Replace the config snapshot and synchronize live `KeyRuntime` & `ProviderCircuit` maps.
    pub fn replace_config(&self, next: ConfigSnapshot) {
        let mut live_key_ids = std::collections::HashSet::new();
        for keys in next.keys_by_provider.values() {
            for k in keys {
                live_key_ids.insert(k.id);
                if let Some(rt) = self.key_runtimes.get(&k.id) {
                    rt.sync_from_db(k);
                } else {
                    self.key_runtimes
                        .insert(k.id, Arc::new(KeyRuntime::from_key(k)));
                }
            }
        }
        self.key_runtimes.retain(|id, _| live_key_ids.contains(id));

        for (&pid, provider) in &next.providers {
            let circuit = self
                .circuits
                .entry(pid)
                .or_insert_with(|| Arc::new(ProviderCircuit::default()))
                .clone();
            if provider.cb_failure_threshold <= 0 {
                circuit.close_if_disabled();
            }
        }
        self.circuits
            .retain(|pid, _| next.providers.contains_key(pid));

        self.config.store(Arc::new(next));
    }

    /// Apply completed gateway-key spend without replacing unrelated config changes.
    pub fn apply_gateway_key_spend(&self, update: GatewayKeySpendUpdate) {
        self.config.rcu(|current| {
            let mut next = current.as_ref().clone();
            let Some(key) = next
                .gateway_keys_by_hash
                .values_mut()
                .find(|key| key.id == update.gateway_key_id)
            else {
                return Arc::clone(current);
            };

            key.spend_total_nano_usd = update.spend_total_nano_usd;
            key.enabled = update.disabled_reason.is_none();
            key.disabled_reason = update.disabled_reason.map(str::to_owned);
            Arc::new(next)
        });
    }

    /// Lock a key if its completed request could not be written to durable spend accounting.
    pub fn lock_gateway_key_for_unknown_cost(&self, gateway_key_id: i64) {
        self.config.rcu(|current| {
            let mut next = current.as_ref().clone();
            let Some(key) = next
                .gateway_keys_by_hash
                .values_mut()
                .find(|key| key.id == gateway_key_id)
            else {
                return Arc::clone(current);
            };
            if key.disabled_reason.as_deref() != Some("manual") {
                key.enabled = false;
                key.disabled_reason = Some("unknown_cost".to_string());
            }
            Arc::new(next)
        });
    }

    pub(crate) fn clear_pending_unknown_cost(&self, id: i64, request_id: &str) {
        self.pending_unknown_costs
            .remove_if(&id, |_, pending| pending == request_id);
    }

    pub fn key_runtime(&self, key: &ProviderKey) -> Arc<KeyRuntime> {
        self.key_runtimes
            .entry(key.id)
            .or_insert_with(|| Arc::new(KeyRuntime::from_key(key)))
            .clone()
    }

    pub fn provider_circuit(&self, provider_id: i64) -> Arc<ProviderCircuit> {
        self.circuits
            .entry(provider_id)
            .or_insert_with(|| Arc::new(ProviderCircuit::default()))
            .clone()
    }

    /// Order usable keys for a provider according to its strategy (`sequential`, `round_robin`, `weighted`).
    pub fn select_keys(
        &self,
        provider: &Provider,
        keys: &[ProviderKey],
        now: i64,
    ) -> Vec<ProviderKey> {
        let mut usable: Vec<ProviderKey> = keys
            .iter()
            .filter(|k| self.key_runtime(k).is_usable(now))
            .cloned()
            .collect();

        usable.sort_by_key(|k| (k.priority, k.id));
        if usable.len() < 2 {
            return usable;
        }

        match provider.key_strategy {
            KeyStrategy::Sequential => usable,
            KeyStrategy::RoundRobin => {
                let cursor_ref = self
                    .rr_cursors
                    .entry(provider.id)
                    .or_insert_with(|| AtomicUsize::new(0));
                let idx = cursor_ref.fetch_add(1, Ordering::Relaxed) % usable.len();
                usable.rotate_left(idx);
                usable
            }
            KeyStrategy::Weighted => {
                let total_weight: usize = usable.iter().map(|k| k.weight.max(1) as usize).sum();
                let cursor_ref = self
                    .rr_cursors
                    .entry(provider.id)
                    .or_insert_with(|| AtomicUsize::new(0));
                let slot = cursor_ref.fetch_add(1, Ordering::Relaxed) % total_weight.max(1);
                let mut acc = 0usize;
                let mut chosen = 0usize;
                for (i, k) in usable.iter().enumerate() {
                    acc += k.weight.max(1) as usize;
                    if slot < acc {
                        chosen = i;
                        break;
                    }
                }
                usable.rotate_left(chosen);
                usable
            }
        }
    }
}

/// Translate a classified error action into a `KeyStatePatch` (or `None` when key is not penalized).
pub fn patch_for_action(
    provider: &Provider,
    action: ErrorAction,
    reason: &str,
    _cooldown_s: Option<i64>,
    status: u16,
    now: i64,
) -> Option<KeyStatePatch> {
    let truncated: String = reason.chars().take(300).collect();
    match action {
        ErrorAction::Exhausted => Some(KeyStatePatch {
            status: KeyStatus::Exhausted,
            status_reason: Some(truncated),
            status_code: None,
            cooldown_until: None,
            next_recheck_at: if provider.recheck_mode != crate::db::models::RecheckMode::Manual {
                Some(now + (provider.recheck_hours * 3_600_000.0) as i64)
            } else {
                None
            },
        }),
        ErrorAction::InvalidKey => Some(KeyStatePatch {
            status: KeyStatus::Invalid,
            status_reason: Some(truncated),
            status_code: if status > 0 {
                Some(status as i64)
            } else {
                None
            },
            cooldown_until: None,
            next_recheck_at: None,
        }),
        ErrorAction::RateLimited | ErrorAction::UpstreamError | ErrorAction::ClientError => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::models::{BalanceMode, ProtocolMode, RecheckMode, Settings, WireFormat};
    use crate::domain::pricing::PriceIndex;
    use std::collections::{BTreeMap, HashMap};

    fn make_provider(strategy: KeyStrategy) -> Provider {
        Provider {
            id: 1,
            name: "p1".into(),
            provider_type: "relay".into(),
            base_url: "https://example.com".into(),
            formats: vec![WireFormat::OpenAiChat],
            protocol_mode: ProtocolMode::Passthrough,
            key_strategy: strategy,
            model_map: BTreeMap::new(),
            models: vec![],
            models_fetched_at: None,
            model_allowlist: false,
            balance_mode: BalanceMode::None,
            balance_path: None,
            balance_field: None,
            balance_divisor: 1.0,
            recheck_mode: RecheckMode::Auto,
            recheck_hours: 6.0,
            test_model: None,
            parse_usage: true,
            supports_streaming: true,
            timeout_ms: 30_000,
            stream_idle_timeout_ms: 60_000,
            max_concurrency: 0,
            cb_failure_threshold: 3,
            cb_cooldown_s: 30,
            extra_headers: BTreeMap::new(),
            enabled: true,
            health_status: "healthy".into(),
            last_health_check_at: None,
            last_health_error: None,
            created_at: 0,
        }
    }

    fn make_key(id: i64, priority: i64, weight: i64) -> ProviderKey {
        ProviderKey {
            id,
            provider_id: 1,
            alias: format!("k{id}"),
            key_enc: "enc".into(),
            key_version: 1,
            key_hint: "sk-1".into(),
            priority,
            weight,
            max_concurrency: None,
            status: KeyStatus::Active,
            status_reason: None,
            status_code: None,
            status_changed_at: None,
            cooldown_until: None,
            next_recheck_at: None,
            balance: None,
            balance_checked_at: None,
            created_at: 0,
        }
    }

    #[test]
    fn round_robin_and_weighted_selection() {
        let keys = vec![make_key(1, 0, 3), make_key(2, 1, 1)];
        let snap = ConfigSnapshot {
            version: 1,
            providers: HashMap::new(),
            keys_by_provider: HashMap::from([(1, keys.clone())]),
            routes: vec![],
            rules: vec![],
            gateway_keys_by_hash: HashMap::new(),
            settings: Settings::default(),
            prices: PriceIndex::default(),
        };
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
        cb.acquire_permit(1000)
            .unwrap()
            .record_upstream_failure(1, 10, "timeout", 1000);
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
        cb.acquire_permit(2000)
            .unwrap()
            .record_upstream_failure(1, 60, "503", 2000);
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
