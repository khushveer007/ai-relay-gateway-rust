use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use futures_util::StreamExt;
use rand::Rng;
use serde_json::json;
use tokio::sync::mpsc;

use crate::crypto::{decrypt_secret, sha256_hex};
use crate::db::models::{
    now_ms, Attempt, ErrorAction, GatewayKey, KeyStatePatch, KeyStatus, KeyStrategy, ProtocolMode,
    Provider, RequestLogEntry, WireFormat,
};
use crate::db::ConfigSnapshot;
use crate::domain::error_rules::{
    classify, is_per_request_balance_shortfall, parse_retry_after, Classification,
};
use crate::domain::model_map::map_model;
use crate::domain::pricing::{price_usage, resolve_price, PriceResolution, TokenUsage};
use crate::domain::routing::{
    candidate_providers, mapped_provider, resolve_gateway_model, resolve_route,
};
use crate::domain::runtime::{patch_for_action, KeyPermit, RuntimeState};
use crate::proxy::formats::{
    build_client_headers, build_upstream_headers, build_upstream_url, detect_format,
    disable_request_streaming, error_response, extract_client_tokens, extract_request_model,
    looks_like_json_error, replace_request_model_bytes, translate_request_if_needed,
};
use crate::proxy::sse::{
    extract_image_usage, peek_sse_stream, synthesize_sse_from_json, PeekOutcome, UsageTap,
};
use crate::security::validate_upstream_url;
use crate::state::AppState;

const HARD_ATTEMPT_CAP: usize = 40;
const PENDING_QUEUE_MESSAGE: &str = "too many pending requests";
const PENDING_QUEUE_RETRIES: u32 = 2;
const PENDING_QUEUE_MAX_BACKOFF_MS: u64 = 2_000;
const PENDING_QUEUE_MAX_DELAY_SECS: u64 = 5;

struct FailureInfo {
    status: u16,
    text: String,
    headers: Option<HeaderMap>,
    cls: Classification,
}

struct PreparedProvider {
    target_format: WireFormat,
    upstream_model: Option<String>,
    upstream_body: Option<Bytes>,
    upstream_url: String,
    forced_non_stream: bool,
}

struct GatewayConcurrencyGuard {
    counter: Arc<AtomicU32>,
}

struct UnknownSpendGuard {
    state: AppState,
    gateway_key_id: i64,
    request_id: String,
    armed: bool,
}

impl UnknownSpendGuard {
    fn new(state: &AppState, gateway_key_id: i64, request_id: &str) -> Self {
        Self {
            state: state.clone(),
            gateway_key_id,
            request_id: request_id.to_owned(),
            armed: true,
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for UnknownSpendGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let state = self.state.clone();
        let gateway_key_id = self.gateway_key_id;
        let is_capped = state
            .runtime
            .config
            .load()
            .gateway_keys
            .by_id
            .get(&gateway_key_id)
            .is_some_and(|key| key.spend_limit_nano_usd.is_some());
        if !is_capped {
            return;
        }
        // Drop cannot await SQLite. Block admission first, even while another
        // request or configuration reload owns the state lock.
        let request_id = std::mem::take(&mut self.request_id);
        state
            .runtime
            .pending_unknown_costs
            .insert(gateway_key_id, request_id.clone());
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let _guard = state.gateway_key_state_lock.lock().await;
                if state
                    .runtime
                    .pending_unknown_costs
                    .get(&gateway_key_id)
                    .is_some_and(|pending| *pending == request_id)
                {
                    state
                        .persist_unknown_cost(gateway_key_id, &request_id)
                        .await;
                }
            });
        }
    }
}

async fn complete_request_with_guard(
    state: &AppState,
    entry: RequestLogEntry,
    spend_guard: UnknownSpendGuard,
) {
    let request_id = entry.request_id.clone();
    let completion = spawn_request_completion(state.clone(), entry, Some(spend_guard));
    if let Err(err) = completion.await {
        tracing::error!(error = %err, request_id = %request_id, "request accounting task failed");
    }
}

fn spawn_request_completion(
    state: AppState,
    entry: RequestLogEntry,
    spend_guard: Option<UnknownSpendGuard>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        state.complete_request(entry).await;
        if let Some(mut guard) = spend_guard {
            guard.disarm();
        }
    })
}

impl Drop for GatewayConcurrencyGuard {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::AcqRel);
    }
}

fn acquire_gateway_concurrency(
    state: &AppState,
    gk: &GatewayKey,
) -> Option<GatewayConcurrencyGuard> {
    let limit = gk.max_concurrency.unwrap_or(0);
    if limit <= 0 {
        return None;
    }
    let counter = state
        .runtime
        .gateway_in_flight
        .entry(gk.id)
        .or_insert_with(|| Arc::new(AtomicU32::new(0)))
        .clone();
    let max = limit as u32;
    let mut cur = counter.load(Ordering::Acquire);
    loop {
        if cur >= max {
            return None;
        }
        match counter.compare_exchange_weak(cur, cur + 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return Some(GatewayConcurrencyGuard { counter }),
            Err(actual) => cur = actual,
        }
    }
}

fn authenticate_gateway_key(
    headers: &HeaderMap,
    config: &ConfigSnapshot,
    runtime: &RuntimeState,
    format: WireFormat,
) -> Result<GatewayKey, Response> {
    let tokens = extract_client_tokens(headers);
    if tokens.is_empty() {
        return Err(error_response(
            format,
            401,
            "Missing gateway key. Send it as \"Authorization: Bearer sk-gw-…\" or \"x-api-key\".",
            "authentication_error",
            &[],
        ));
    }
    let mut spending_error = None;
    for token in tokens {
        let hash = sha256_hex(&token);
        if let Some(gk) = config.gateway_keys.get(&hash) {
            let pending_unknown_cost = gk.spend_limit_nano_usd.is_some()
                && runtime.pending_unknown_costs.contains_key(&gk.id)
                && gk.disabled_reason.as_deref() != Some("manual");
            if gk.enabled && !pending_unknown_cost {
                return Ok(gk);
            }
            let reason = if pending_unknown_cost {
                Some("unknown_cost")
            } else {
                gk.disabled_reason.as_deref()
            };
            let (code, message) = match reason {
                Some("spend_limit") => (
                    "spending_limit_reached",
                    "Gateway key lifetime spend cap reached.",
                ),
                Some("unknown_cost") => (
                    "spend_unknown",
                    "Gateway key disabled because a completed upstream request had unknown spend.",
                ),
                _ => continue,
            };
            spending_error = Some(error_response(format, 403, message, code, &[]));
        }
    }
    Err(spending_error.unwrap_or_else(|| {
        error_response(
            format,
            401,
            "Invalid or disabled gateway key.",
            "authentication_error",
            &[],
        )
    }))
}

/// `GET /v1/models`: merged OpenAI + Anthropic compatible model list reachable by the caller's gateway key.
pub async fn handle_models(State(state): State<AppState>, req: Request<Body>) -> Response {
    let format = detect_format(req.uri().path());
    let config = state.runtime.config.load_full();
    let gk = match authenticate_gateway_key(req.headers(), &config, &state.runtime, format) {
        Ok(gk) => gk,
        Err(res) => return res,
    };

    let routes: Vec<_> = if let Some(rid) = gk.route_id {
        config.routes.iter().filter(|r| r.id == rid).collect()
    } else {
        config.routes.iter().collect()
    };

    let mut seen: HashMap<String, String> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for (model, target) in &gk.model_map {
        if model.contains('*') || model.contains('?') {
            continue;
        }
        if let Some(provider) = config
            .providers
            .get(&target.provider_id)
            .filter(|p| p.enabled)
        {
            seen.insert(model.clone(), provider.name.clone());
            order.push(model.clone());
        }
    }
    for route in routes {
        for pid in &route.provider_ids {
            let Some(p) = config.providers.get(pid) else {
                continue;
            };
            if !p.enabled {
                continue;
            }
            for k in p.model_map.keys() {
                if !k.contains('*') && !k.contains('?') && !seen.contains_key(k) {
                    seen.insert(k.clone(), p.name.clone());
                    order.push(k.clone());
                }
            }
            for m in &p.models {
                if !seen.contains_key(m) {
                    seen.insert(m.clone(), p.name.clone());
                    order.push(m.clone());
                }
            }
        }
    }

    let first_id = order.first().cloned();
    let last_id = order.last().cloned();
    let data: Vec<_> = order
        .into_iter()
        .map(|id| {
            let owner = seen.get(&id).cloned().unwrap_or_default();
            json!({
                "id": id,
                "object": "model",
                "type": "model",
                "display_name": id,
                "created": 0,
                "created_at": "1970-01-01T00:00:00Z",
                "owned_by": owner,
            })
        })
        .collect();

    axum::Json(json!({
        "object": "list",
        "data": data,
        "has_more": false,
        "first_id": first_id,
        "last_id": last_id,
    }))
    .into_response()
}

/// Main `/v1/*` proxy handler supporting chat completions, responses, messages, count_tokens, streaming SSE,
/// key rotation, ordered provider failover, circuit breakers, retry budgets, and exact cost capture.
pub async fn handle_proxy(State(state): State<AppState>, req: Request<Body>) -> Response {
    let started_instant = Instant::now();
    let started_ms = now_ms();
    let request_id = uuid::Uuid::new_v4().to_string();

    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let search = req
        .uri()
        .query()
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    let incoming_headers = req.headers().clone();
    let format = detect_format(&path);

    let config = state.runtime.config.load_full();
    let gk = match authenticate_gateway_key(&incoming_headers, &config, &state.runtime, format) {
        Ok(gk) => gk,
        Err(res) => return res,
    };

    // Per-gateway-key RPM rate limit
    if let Some(rpm) = gk.rpm_limit {
        if rpm > 0
            && !state
                .gateway_rpm_limiter
                .check_and_record(&format!("gk:{}", gk.id), rpm as u32)
        {
            return error_response(
                format,
                429,
                "Gateway key rate limit exceeded.",
                "rate_limit_error",
                &[("retry-after", "60".to_string())],
            );
        }
    }

    // Per-gateway-key concurrency guard
    let _gk_guard = if gk.max_concurrency.unwrap_or(0) > 0 {
        match acquire_gateway_concurrency(&state, &gk) {
            Some(g) => Some(g),
            None => {
                return error_response(
                    format,
                    429,
                    "Gateway key concurrency limit exceeded.",
                    "rate_limit_error",
                    &[],
                );
            }
        }
    } else {
        None
    };

    state.runtime.total_requests.fetch_add(1, Ordering::Relaxed);
    if config.settings.retry_budget_percent > 0 {
        state
            .runtime
            .retry_budget
            .deposit_request(config.settings.retry_budget_percent);
    }

    let mut log = RequestLogEntry {
        ts: started_ms,
        request_id: request_id.clone(),
        gateway_key_id: Some(gk.id),
        upstream_completed: false,
        unknown_upstream_cost: false,
        route_id: None,
        format: format.as_str().to_string(),
        path: path.clone(),
        model: None,
        upstream_model: None,
        provider_id: None,
        key_id: None,
        status: 0,
        stream: false,
        latency_ms: 0,
        gateway_overhead_ms: 0,
        upstream_ttfb_ms: None,
        ttfb_ms: None,
        input_tokens: None,
        output_tokens: None,
        cache_tokens: None,
        cache_write_tokens: None,
        cost_nano_usd: None,
        cost_reason: None,
        priced_model: None,
        price_match_type: None,
        price_tier_threshold_tokens: None,
        cache_read_savings_nano_usd: None,
        failovers: 0,
        attempts: Vec::new(),
        error: None,
    };

    let has_body = method != Method::GET && method != Method::HEAD;
    let max_body = state.config.max_proxy_body_bytes;
    let raw_body: Option<Bytes> = if has_body {
        match axum::body::to_bytes(req.into_body(), max_body).await {
            Ok(b) => Some(b),
            Err(_) => {
                log.status = 413;
                log.error = Some("request body too large or unreadable".to_string());
                log.latency_ms = started_instant.elapsed().as_millis() as i64;
                state.enqueue_log(log);
                return error_response(
                    format,
                    413,
                    "Request body exceeds maximum allowed size or could not be read.",
                    "invalid_request_error",
                    &[],
                );
            }
        }
    } else {
        None
    };

    let body_ready_instant = Instant::now();

    let (model, model_span) = if let Some(ref bytes) = raw_body {
        extract_request_model(
            bytes,
            incoming_headers
                .get(axum::http::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
        )
    } else {
        (None, None)
    };
    log.model = model.clone();

    let mapped_target = model
        .as_deref()
        .and_then(|model| resolve_gateway_model(&gk, model));
    let route = resolve_route(&config, &gk, model.as_deref());
    if route.is_none() && mapped_target.is_none() {
        log.status = 503;
        log.error = Some("no route configured".to_string());
        log.latency_ms = started_instant.elapsed().as_millis() as i64;
        state.enqueue_log(log);
        return error_response(
            format,
            503,
            "No route configured. Create a default route in the dashboard.",
            "api_error",
            &[],
        );
    }
    log.route_id = route.map(|route| route.id);

    let candidates = if let Some(target) = mapped_target {
        mapped_provider(&config, target, format)
            .into_iter()
            .collect()
    } else {
        route
            .map(|route| candidate_providers(&config, route, format, model.as_deref()))
            .unwrap_or_default()
    };
    if candidates.is_empty() {
        let msg = if mapped_target.is_some() {
            format!(
                "No enabled mapped provider supports format \"{}\" for model \"{}\".",
                format.as_str(),
                model.as_deref().unwrap_or_default()
            )
        } else {
            format!(
                "No enabled provider on route \"{}\" supports format \"{}\"{}.",
                route.map(|route| route.name.as_str()).unwrap_or_default(),
                format.as_str(),
                model
                    .as_deref()
                    .map(|m| format!(" and model \"{m}\""))
                    .unwrap_or_default()
            )
        };
        log.status = 503;
        log.error = Some(msg.clone());
        log.latency_ms = started_instant.elapsed().as_millis() as i64;
        state.enqueue_log(log);
        return error_response(format, 503, &msg, "api_error", &[]);
    }

    let max_attempts = (config
        .settings
        .max_attempts
        .clamp(1, HARD_ATTEMPT_CAP as i64)) as usize;
    let overall_deadline = started_instant
        + Duration::from_millis(config.settings.request_timeout_ms.max(5_000) as u64);
    let base_backoff_ms = config.settings.retry_base_backoff_ms.clamp(20, 5_000) as u64;
    let keep_retrying_pending = config.settings.keep_retrying_pending_requests;
    let enforce_retry_budget = config.settings.retry_budget_percent > 0;

    let mut attempts: Vec<Attempt> = Vec::new();
    let mut last_failure: Option<FailureInfo> = None;
    let mut retry_budget_exhausted = false;
    let mut circuit_skipped = 0usize;
    let mut gateway_overhead_ms: i64 = 0;
    let mut processing_mark = body_ready_instant;
    let candidate_count = candidates.len();
    let mut prepared: Vec<Option<Option<PreparedProvider>>> =
        (0..candidate_count).map(|_| None).collect();
    let mut provider_retryable = vec![true; candidate_count];
    let mut round = 0usize;

    'rounds: loop {
        if attempts.len() >= max_attempts || Instant::now() >= overall_deadline {
            break 'rounds;
        }
        let mut round_made_attempt = false;
        let mut next_round_retryable = vec![false; candidate_count];
        let mut round_min_delay = Duration::ZERO;
        circuit_skipped = 0;

        'providers: for (provider_idx, provider) in candidates.iter().copied().enumerate() {
            if !provider_retryable[provider_idx] {
                continue 'providers;
            }
            let has_more_providers = provider_retryable
                .iter()
                .skip(provider_idx + 1)
                .any(|&eligible| eligible);
            if attempts.len() >= max_attempts || Instant::now() >= overall_deadline {
                break 'rounds;
            }
            let now = now_ms();
            let circuit = state.runtime.provider_circuit(provider.id);
            let mut circuit_permit = match circuit.acquire_permit(now) {
                Some(p) => Some(p),
                None => {
                    circuit_skipped += 1;
                    continue 'providers;
                }
            };

            let provider_keys = config
                .keys_by_provider
                .get(&provider.id)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let mut ordered_keys = state.runtime.select_keys(provider, provider_keys, now);
            if ordered_keys.is_empty() {
                continue 'providers;
            }
            if round > 0
                && provider.key_strategy == KeyStrategy::Sequential
                && ordered_keys.len() > 1
            {
                let rot = round % ordered_keys.len();
                ordered_keys.rotate_left(rot);
            }

            // Compute target format, mapped model, rewritten body, and SSRF check once per provider.
            if prepared[provider_idx].is_none() {
                let target_format = if provider.formats.contains(&format) {
                    format
                } else if provider.protocol_mode == ProtocolMode::Translate {
                    match format {
                        WireFormat::OpenAiChat
                            if provider.formats.contains(&WireFormat::Anthropic) =>
                        {
                            WireFormat::Anthropic
                        }
                        WireFormat::Anthropic
                            if provider.formats.contains(&WireFormat::OpenAiChat) =>
                        {
                            WireFormat::OpenAiChat
                        }
                        _ => format,
                    }
                } else {
                    format
                };

                let upstream_model = model.as_deref().map(|m| {
                    mapped_target
                        .map(|target| target.model.clone())
                        .unwrap_or_else(|| map_model(provider, m))
                });
                let mapped_body: Option<Bytes> = raw_body.as_ref().map(|bytes| {
                    if let Some(ref um) = upstream_model {
                        if model.as_deref() != Some(um.as_str()) {
                            return replace_request_model_bytes(bytes, model_span, um);
                        }
                    }
                    bytes.clone()
                });

                let (upstream_path, mut upstream_body) = if let Some(ref b) = mapped_body {
                    if target_format != format {
                        if let Some((tp, tb)) =
                            translate_request_if_needed(format, target_format, &path, b)
                        {
                            (tp, Some(tb))
                        } else {
                            (path.clone(), Some(b.clone()))
                        }
                    } else {
                        (path.clone(), Some(b.clone()))
                    }
                } else {
                    (path.clone(), None)
                };

                let mut forced_non_stream = false;
                if !provider.supports_streaming {
                    if let Some(ref body) = upstream_body {
                        if let Some(rewritten) = disable_request_streaming(body, target_format) {
                            upstream_body = Some(rewritten);
                            forced_non_stream = true;
                        }
                    }
                }

                let upstream_url = build_upstream_url(&provider.base_url, &upstream_path, &search);
                if let Err(err) =
                    validate_upstream_url(&upstream_url, state.config.allow_private_upstreams)
                {
                    tracing::warn!(provider = %provider.name, error = %err, "SSRF check blocked provider URL");
                    prepared[provider_idx] = Some(None);
                } else {
                    prepared[provider_idx] = Some(Some(PreparedProvider {
                        target_format,
                        upstream_model,
                        upstream_body,
                        upstream_url,
                        forced_non_stream,
                    }));
                }
            }
            let Some(prep) = prepared[provider_idx].as_ref().and_then(Option::as_ref) else {
                continue 'providers;
            };
            let target_format = prep.target_format;
            let upstream_model = &prep.upstream_model;
            let upstream_body = &prep.upstream_body;
            let upstream_url = &prep.upstream_url;

            let key_count = ordered_keys.len();
            let mut keys = ordered_keys
                .into_iter()
                .enumerate()
                .map(|(idx, key)| (idx, key, 0));
            let mut retry_key = None;
            while let Some((key_idx, key, queue_retries)) = retry_key.take().or_else(|| keys.next())
            {
                let has_more_keys = key_idx + 1 < key_count;
                let unlimited_queue_retry = keep_retrying_pending && queue_retries > 0;
                if (!unlimited_queue_retry && attempts.len() >= max_attempts)
                    || Instant::now() >= overall_deadline
                {
                    break 'rounds;
                }
                let kr = state.runtime.key_runtime(&key);
                if !kr.is_usable(now_ms()) {
                    continue;
                }

                // Acquire per-key concurrency permit (released automatically when dropped or stream ends)
                let key_conc_limit = key
                    .max_concurrency
                    .unwrap_or(provider.max_concurrency)
                    .max(0) as u32;
                let Some(permit) = kr.try_acquire(key_conc_limit) else {
                    continue;
                };

                let api_key =
                    match decrypt_secret(&key.key_enc, state.config.encryption_key.as_str()) {
                        Ok(k) => k,
                        Err(_) => {
                            let reason = "cannot decrypt key (ENCRYPTION_KEY changed?)".to_string();
                            attempts.push(Attempt {
                                provider_id: provider.id,
                                provider: provider.name.clone(),
                                key_id: key.id,
                                key: if key.alias.is_empty() {
                                    key.key_hint.clone()
                                } else {
                                    key.alias.clone()
                                },
                                model: upstream_model
                                    .clone()
                                    .or_else(|| model.clone())
                                    .unwrap_or_default(),
                                status: 0,
                                action: ErrorAction::InvalidKey.as_str().to_string(),
                                reason: Some(reason.clone()),
                                ms: 0,
                            });
                            last_failure = Some(FailureInfo {
                                status: 0,
                                text: reason.clone(),
                                headers: None,
                                cls: Classification {
                                    action: ErrorAction::InvalidKey,
                                    rule_id: None,
                                    cooldown_s: None,
                                    reason,
                                },
                            });
                            continue;
                        }
                    };

                if enforce_retry_budget
                    && !attempts.is_empty()
                    && !unlimited_queue_retry
                    && !state.runtime.retry_budget.try_consume_retry()
                {
                    if queue_retries > 0 {
                        continue;
                    }
                    retry_budget_exhausted = true;
                    break 'rounds;
                }

                let mut upstream_headers = build_upstream_headers(
                    &incoming_headers,
                    target_format,
                    api_key.as_str(),
                    &provider.extra_headers,
                );
                if prep.forced_non_stream
                    && !provider
                        .extra_headers
                        .keys()
                        .any(|k| k.eq_ignore_ascii_case("accept"))
                {
                    upstream_headers.insert(
                        axum::http::header::ACCEPT,
                        HeaderValue::from_static("application/json"),
                    );
                }
                let attempt_started = Instant::now();
                gateway_overhead_ms += processing_mark.elapsed().as_millis() as i64;

                let remaining_deadline = overall_deadline.saturating_duration_since(Instant::now());
                let provider_timeout =
                    Duration::from_millis(provider.timeout_ms.clamp(1_000, 300_000) as u64);
                let req_timeout = remaining_deadline.min(provider_timeout);

                let mut req_builder = state
                    .upstream
                    .http()
                    .request(method.clone(), upstream_url)
                    .headers(upstream_headers);
                if let Some(ref b) = upstream_body {
                    req_builder = req_builder.body(b.clone());
                }

                let send_res = tokio::time::timeout(req_timeout, req_builder.send()).await;
                round_made_attempt = true;

                let attempt_key_label = if key.alias.is_empty() {
                    key.key_hint.clone()
                } else {
                    key.alias.clone()
                };
                let attempt_model = upstream_model
                    .clone()
                    .or_else(|| model.clone())
                    .unwrap_or_default();

                let mut attempt_record = Attempt {
                    provider_id: provider.id,
                    provider: provider.name.clone(),
                    key_id: key.id,
                    key: attempt_key_label,
                    model: attempt_model,
                    status: 0,
                    action: "OK".to_string(),
                    reason: None,
                    ms: 0,
                };

                let failure: FailureInfo = match send_res {
                    Err(_) => {
                        let msg = format!("timeout after {} ms", req_timeout.as_millis());
                        attempt_record.ms = attempt_started.elapsed().as_millis() as u64;
                        FailureInfo {
                            status: 0,
                            text: msg.clone(),
                            headers: None,
                            cls: classify(&config.rules, provider.id, 0, &msg, None),
                        }
                    }
                    Ok(Err(err)) => {
                        let msg = format!("network error: {err}");
                        attempt_record.ms = attempt_started.elapsed().as_millis() as u64;
                        FailureInfo {
                            status: 0,
                            text: msg.clone(),
                            headers: None,
                            cls: classify(&config.rules, provider.id, 0, &msg, None),
                        }
                    }
                    Ok(Ok(up_res)) => {
                        let status = up_res.status().as_u16();
                        let up_headers = up_res.headers().clone();
                        attempt_record.status = status;

                        let content_type = up_headers
                            .get(axum::http::header::CONTENT_TYPE)
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        let retry_after = up_headers
                            .get("retry-after")
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_string);

                        if !(200..300).contains(&status) {
                            let body_text = up_res.text().await.unwrap_or_default();
                            attempt_record.ms = attempt_started.elapsed().as_millis() as u64;
                            FailureInfo {
                                status,
                                cls: classify(
                                    &config.rules,
                                    provider.id,
                                    status,
                                    &body_text,
                                    retry_after.as_deref(),
                                ),
                                text: body_text,
                                headers: Some(up_headers),
                            }
                        } else if content_type.contains("text/event-stream") {
                            let peek_timeout = req_timeout
                                .saturating_sub(attempt_started.elapsed())
                                .max(Duration::from_secs(2));
                            let byte_stream = up_res.bytes_stream();
                            match peek_sse_stream(byte_stream, peek_timeout).await {
                                Err(err_msg) => {
                                    attempt_record.ms =
                                        attempt_started.elapsed().as_millis() as u64;
                                    FailureInfo {
                                        status: 0,
                                        cls: classify(
                                            &config.rules,
                                            provider.id,
                                            0,
                                            &err_msg,
                                            None,
                                        ),
                                        text: err_msg,
                                        headers: Some(up_headers),
                                    }
                                }
                                Ok(PeekOutcome::Error { head_text }) => {
                                    attempt_record.ms =
                                        attempt_started.elapsed().as_millis() as u64;
                                    FailureInfo {
                                        status: 200,
                                        cls: classify(
                                            &config.rules,
                                            provider.id,
                                            200,
                                            &head_text,
                                            None,
                                        ),
                                        text: head_text,
                                        headers: Some(up_headers),
                                    }
                                }
                                Ok(PeekOutcome::Content { head, rest }) => {
                                    let upstream_ttfb_ms =
                                        attempt_started.elapsed().as_millis() as i64;
                                    let ttfb_ms = started_instant.elapsed().as_millis() as i64;
                                    attempt_record.ms = upstream_ttfb_ms as u64;
                                    attempts.push(attempt_record);

                                    if let Some(cp) = circuit_permit.take() {
                                        cp.record_success(upstream_ttfb_ms as f64);
                                    }
                                    if kr.health().status != KeyStatus::Active {
                                        let st = state.clone();
                                        let k = key.clone();
                                        tokio::spawn(async move {
                                            let _ = st
                                                .apply_key_patch(&k, KeyStatePatch::active(), false)
                                                .await;
                                        });
                                    }

                                    log.upstream_completed = true;
                                    log.provider_id = Some(provider.id);
                                    log.key_id = Some(key.id);
                                    log.upstream_model = upstream_model.clone();
                                    log.status = status;
                                    log.stream = true;
                                    log.gateway_overhead_ms = gateway_overhead_ms;
                                    log.upstream_ttfb_ms = Some(upstream_ttfb_ms);
                                    log.ttfb_ms = Some(ttfb_ms);
                                    log.failovers = attempts.len().saturating_sub(1) as i64;
                                    log.attempts = attempts;

                                    let resolution =
                                        resolve_price(&config.prices, upstream_model.as_deref());
                                    let idle_timeout = Duration::from_millis(
                                        provider
                                            .stream_idle_timeout_ms
                                            .max(config.settings.stream_idle_timeout_ms)
                                            .clamp(5_000, 600_000)
                                            as u64,
                                    );
                                    let spend_guard =
                                        Some(UnknownSpendGuard::new(&state, gk.id, &request_id));

                                    return stream_response_to_client(
                                        state,
                                        provider,
                                        status,
                                        &up_headers,
                                        head,
                                        rest,
                                        log,
                                        started_instant,
                                        Arc::clone(&config),
                                        resolution,
                                        target_format,
                                        idle_timeout,
                                        permit,
                                        spend_guard,
                                    );
                                }
                            }
                        } else {
                            // Non-streaming 2xx response
                            let upstream_ttfb_ms = attempt_started.elapsed().as_millis() as i64;
                            match up_res.bytes().await {
                                Err(err) => {
                                    let msg = format!("upstream read error: {err}");
                                    attempt_record.ms =
                                        attempt_started.elapsed().as_millis() as u64;
                                    FailureInfo {
                                        status: 0,
                                        text: msg.clone(),
                                        headers: Some(up_headers),
                                        cls: classify(&config.rules, provider.id, 0, &msg, None),
                                    }
                                }
                                Ok(body_bytes) => {
                                    let starts_json_obj = body_bytes
                                        .iter()
                                        .find(|b| !b.is_ascii_whitespace())
                                        .is_some_and(|&b| b == b'{');
                                    let body_text = if starts_json_obj {
                                        Some(String::from_utf8_lossy(&body_bytes))
                                    } else {
                                        None
                                    };
                                    if let Some(bt) =
                                        body_text.as_deref().filter(|t| looks_like_json_error(t))
                                    {
                                        attempt_record.ms =
                                            attempt_started.elapsed().as_millis() as u64;
                                        FailureInfo {
                                            status: 200,
                                            cls: classify(
                                                &config.rules,
                                                provider.id,
                                                200,
                                                bt,
                                                None,
                                            ),
                                            text: bt.to_string(),
                                            headers: Some(up_headers),
                                        }
                                    } else {
                                        let ttfb_ms = started_instant.elapsed().as_millis() as i64;
                                        let latency_ms = ttfb_ms;
                                        attempt_record.ms =
                                            attempt_started.elapsed().as_millis() as u64;
                                        attempts.push(attempt_record);

                                        if let Some(cp) = circuit_permit.take() {
                                            cp.record_success(upstream_ttfb_ms as f64);
                                        }
                                        if kr.health().status != KeyStatus::Active {
                                            let st = state.clone();
                                            let k = key.clone();
                                            tokio::spawn(async move {
                                                let _ = st
                                                    .apply_key_patch(
                                                        &k,
                                                        KeyStatePatch::active(),
                                                        false,
                                                    )
                                                    .await;
                                            });
                                        }

                                        let mut usage = TokenUsage::default();
                                        if provider.parse_usage
                                            && matches!(
                                                target_format,
                                                WireFormat::OpenAiImageGeneration
                                                    | WireFormat::OpenAiImageEdit
                                            )
                                        {
                                            usage = extract_image_usage(&body_bytes);
                                        } else if provider.parse_usage {
                                            if let Some(ref bt) = body_text {
                                                let mut tap = UsageTap::new(target_format);
                                                tap.read_body(bt);
                                                usage = tap.usage;
                                            }
                                        }

                                        let resolution = resolve_price(
                                            &config.prices,
                                            upstream_model.as_deref(),
                                        );
                                        let mut priced = price_usage(
                                            &config.prices,
                                            &resolution,
                                            target_format.as_str(),
                                            &usage,
                                        );
                                        if path == "/v1/messages/count_tokens" {
                                            priced.cost_nano_usd = Some(0);
                                            priced.cost_reason = None;
                                        }

                                        let synthesized_sse = if prep.forced_non_stream {
                                            synthesize_sse_from_json(target_format, &body_bytes)
                                        } else {
                                            None
                                        };
                                        let is_synthesized_sse = synthesized_sse.is_some();

                                        log.upstream_completed = true;
                                        log.provider_id = Some(provider.id);
                                        log.key_id = Some(key.id);
                                        log.upstream_model = upstream_model.clone();
                                        log.status = status;
                                        log.stream = is_synthesized_sse;
                                        log.latency_ms = latency_ms;
                                        log.gateway_overhead_ms = gateway_overhead_ms;
                                        log.upstream_ttfb_ms = Some(upstream_ttfb_ms);
                                        log.ttfb_ms = Some(ttfb_ms);
                                        log.input_tokens = usage.input;
                                        log.output_tokens = usage.output;
                                        log.cache_tokens = usage.cache;
                                        log.cache_write_tokens = usage.cache_write;
                                        log.cost_nano_usd = priced.cost_nano_usd;
                                        log.cost_reason = priced.cost_reason;
                                        log.priced_model = priced.priced_model;
                                        log.price_match_type =
                                            Some(priced.price_match_type.as_str().to_string());
                                        log.price_tier_threshold_tokens =
                                            priced.price_tier_threshold_tokens;
                                        log.cache_read_savings_nano_usd =
                                            priced.cache_read_savings_nano_usd;
                                        log.failovers = attempts.len().saturating_sub(1) as i64;
                                        log.attempts = attempts;

                                        let extra_headers = [
                                            ("x-gateway-provider", provider.name.clone()),
                                            ("x-gateway-attempts", log.attempts.len().to_string()),
                                            (
                                                "x-gateway-overhead-ms",
                                                gateway_overhead_ms.to_string(),
                                            ),
                                            ("x-request-id", request_id.clone()),
                                        ];
                                        let mut client_headers =
                                            build_client_headers(&up_headers, &extra_headers);
                                        let response_body = if let Some(sse_bytes) = synthesized_sse
                                        {
                                            client_headers.insert(
                                                axum::http::header::CONTENT_TYPE,
                                                HeaderValue::from_static(
                                                    "text/event-stream; charset=utf-8",
                                                ),
                                            );
                                            client_headers.insert(
                                                axum::http::header::CACHE_CONTROL,
                                                HeaderValue::from_static("no-cache, no-transform"),
                                            );
                                            client_headers.insert(
                                                HeaderName::from_static("x-accel-buffering"),
                                                HeaderValue::from_static("no"),
                                            );
                                            sse_bytes
                                        } else {
                                            body_bytes
                                        };
                                        let spend_guard =
                                            UnknownSpendGuard::new(&state, gk.id, &request_id);
                                        complete_request_with_guard(&state, log, spend_guard).await;

                                        let mut res = (
                                            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
                                            response_body,
                                        )
                                            .into_response();
                                        *res.headers_mut() = client_headers;
                                        return res;
                                    }
                                }
                            }
                        }
                    }
                };

                // Release concurrency permit before backoff or failover
                drop(permit);

                attempt_record.action = failure.cls.action.as_str().to_string();
                attempt_record.reason = Some(failure.cls.reason.clone());
                attempts.push(attempt_record);

                let action = failure.cls.action;
                let reason = failure.cls.reason.clone();
                let cooldown_s = failure.cls.cooldown_s;
                let fail_status = failure.status;

                match action {
                    ErrorAction::ClientError => {
                        // Never retry client validation errors; return upstream 4xx directly.
                        log.provider_id = Some(provider.id);
                        log.key_id = Some(key.id);
                        log.upstream_model = upstream_model.clone();
                        log.status = if fail_status > 0 { fail_status } else { 400 };
                        log.latency_ms = started_instant.elapsed().as_millis() as i64;
                        log.gateway_overhead_ms = gateway_overhead_ms;
                        log.failovers = attempts.len().saturating_sub(1) as i64;
                        log.error = Some(reason);
                        log.attempts = attempts;

                        let extra = [
                            ("x-gateway-provider", provider.name.clone()),
                            ("x-gateway-attempts", log.attempts.len().to_string()),
                            ("x-request-id", request_id),
                        ];
                        let client_headers = failure
                            .headers
                            .as_ref()
                            .map(|h| build_client_headers(h, &extra))
                            .unwrap_or_else(|| {
                                let mut h = HeaderMap::new();
                                h.insert(
                                    axum::http::header::CONTENT_TYPE,
                                    HeaderValue::from_static("application/json"),
                                );
                                h
                            });
                        let status_code =
                            StatusCode::from_u16(log.status).unwrap_or(StatusCode::BAD_REQUEST);
                        state.enqueue_log(log);
                        let mut res = (status_code, failure.text).into_response();
                        *res.headers_mut() = client_headers;
                        return res;
                    }
                    ErrorAction::RateLimited
                        if is_pending_queue_rejection(fail_status, &reason) =>
                    {
                        // The provider rejected admission to its queue. The key remains usable.
                        let retry_after = failure.headers.as_ref().and_then(upstream_retry_after);
                        last_failure = Some(failure);
                        if keep_retrying_pending || attempts.len() < max_attempts {
                            let jitter_ms = rand::thread_rng().gen_range(0..=250);
                            if let Some(delay) = pending_queue_retry_delay(
                                queue_retries,
                                base_backoff_ms,
                                jitter_ms,
                                retry_after,
                                keep_retrying_pending,
                            ) {
                                if Instant::now() + delay < overall_deadline {
                                    tokio::time::sleep(delay).await;
                                    processing_mark = Instant::now();
                                    retry_key =
                                        Some((key_idx, key, queue_retries.saturating_add(1)));
                                    continue;
                                }
                            }
                        }
                    }
                    ErrorAction::Exhausted
                        if is_per_request_balance_shortfall(&reason)
                            || is_per_request_balance_shortfall(&failure.text) =>
                    {
                        // The upstream rejected this request's pre-hold/estimated cost while the
                        // key still has positive balance (e.g. `estimated ¥4.47, current ¥4.02`).
                        // Keep the key active for smaller requests and fail over to any other
                        // keys/providers. If another request is concurrently in flight on this key
                        // (holding temporary pre-deducted balance), retry across rounds until it
                        // settles.
                        if kr.in_flight.load(Ordering::Acquire) > 0 {
                            next_round_retryable[provider_idx] = true;
                            round_min_delay =
                                round_min_delay.max(Duration::from_millis(base_backoff_ms));
                        }
                        last_failure = Some(failure);
                    }
                    ErrorAction::Exhausted | ErrorAction::InvalidKey => {
                        if let Some(patch) = patch_for_action(
                            provider,
                            action,
                            &reason,
                            cooldown_s,
                            fail_status,
                            now_ms(),
                        ) {
                            // Apply immediately in-memory so concurrent requests skip this key without delay
                            kr.apply_patch(&patch, now_ms(), false);
                            let st = state.clone();
                            let k = key.clone();
                            tokio::spawn(async move {
                                if let Err(err) = st.apply_key_patch(&k, patch, false).await {
                                    tracing::warn!(key_id = k.id, error = %err, "failed to persist key patch");
                                }
                            });
                        }
                        last_failure = Some(failure);
                    }
                    ErrorAction::RateLimited => {
                        // Fail over to the next key/provider without putting the key on cooldown.
                        // Retry short-lived 429s across rounds unless upstream requested a long Retry-After.
                        let retry_after = failure.headers.as_ref().and_then(upstream_retry_after);
                        if fail_status != 403 {
                            match retry_after {
                                None => {
                                    next_round_retryable[provider_idx] = true;
                                }
                                Some(secs) if secs <= PENDING_QUEUE_MAX_DELAY_SECS as i64 => {
                                    next_round_retryable[provider_idx] = true;
                                    round_min_delay = round_min_delay
                                        .max(Duration::from_secs(secs.max(0) as u64));
                                }
                                Some(_) => {}
                            }
                        }
                        last_failure = Some(failure);
                    }
                    ErrorAction::UpstreamError => {
                        if let Some(cp) = circuit_permit.take() {
                            cp.record_upstream_failure(
                                provider.cb_failure_threshold.max(0) as u32,
                                provider.cb_cooldown_s,
                                &reason,
                                now_ms(),
                            );
                        }
                        if let Some(secs) = failure.headers.as_ref().and_then(upstream_retry_after)
                        {
                            if secs <= PENDING_QUEUE_MAX_DELAY_SECS as i64 {
                                round_min_delay =
                                    round_min_delay.max(Duration::from_secs(secs.max(0) as u64));
                            }
                        }
                        next_round_retryable[provider_idx] = true;
                        last_failure = Some(failure);
                        if attempts.len() < max_attempts
                            && has_more_providers
                            && !apply_jittered_backoff(
                                attempts.len(),
                                base_backoff_ms,
                                Duration::ZERO,
                                overall_deadline,
                            )
                            .await
                        {
                            break 'rounds;
                        }
                        processing_mark = Instant::now();
                        continue 'providers; // try next provider in this round before retrying this one
                    }
                }
                if attempts.len() < max_attempts
                    && (has_more_keys || has_more_providers)
                    && !apply_jittered_backoff(
                        attempts.len(),
                        base_backoff_ms,
                        Duration::ZERO,
                        overall_deadline,
                    )
                    .await
                {
                    break 'rounds;
                }
                processing_mark = Instant::now();
            }
        }

        if !round_made_attempt
            || attempts.len() >= max_attempts
            || Instant::now() >= overall_deadline
        {
            break 'rounds;
        }

        let now = now_ms();
        let any_candidate_available = candidates.iter().enumerate().any(|(idx, p)| {
            next_round_retryable[idx]
                && !matches!(prepared[idx], Some(None))
                && state.runtime.provider_circuit(p.id).can_attempt_now(now)
                && config.keys_by_provider.get(&p.id).is_some_and(|keys| {
                    keys.iter()
                        .any(|k| state.runtime.key_runtime(k).is_usable(now))
                })
        });
        if !any_candidate_available {
            break 'rounds;
        }

        if !apply_jittered_backoff(
            attempts.len(),
            base_backoff_ms,
            round_min_delay,
            overall_deadline,
        )
        .await
        {
            break 'rounds;
        }
        processing_mark = Instant::now();
        provider_retryable = next_round_retryable;
        round += 1;
    }

    // All candidate providers/keys failed or were unavailable.
    let summary = if attempts.is_empty() {
        if circuit_skipped == candidate_count {
            "all providers temporarily isolated by circuit breaker".to_string()
        } else {
            "no usable keys (all exhausted, invalid, disabled, or at concurrency limit)".to_string()
        }
    } else {
        attempts
            .iter()
            .map(|a| format!("{}/{}: {}", a.provider, a.key, a.action))
            .collect::<Vec<_>>()
            .join(", ")
    };

    let actions: HashSet<&str> = attempts.iter().map(|a| a.action.as_str()).collect();
    let (status, err_type) = if retry_budget_exhausted {
        (503, "retry_budget_exhausted")
    } else if attempts.is_empty() && circuit_skipped > 0 {
        (503, "circuit_open")
    } else if attempts.is_empty()
        || actions
            .iter()
            .all(|&a| a == "EXHAUSTED" || a == "INVALID_KEY")
    {
        (402, "billing_error")
    } else if actions
        .iter()
        .all(|&a| a == "RATE_LIMITED" || a == "EXHAUSTED" || a == "INVALID_KEY")
    {
        (429, "rate_limit_error")
    } else {
        (502, "api_error")
    };

    let last_msg = last_failure
        .as_ref()
        .map(|f| format!(" Last error: {}", f.cls.reason))
        .unwrap_or_default();
    let msg = format!(
        "[gateway] All providers on route \"{}\" failed ({}).{}",
        route
            .map(|route| route.name.as_str())
            .unwrap_or("gateway key model mapping"),
        summary,
        last_msg
    );

    log.status = status;
    log.latency_ms = started_instant.elapsed().as_millis() as i64;
    log.gateway_overhead_ms = gateway_overhead_ms;
    log.failovers = attempts.len().saturating_sub(1) as i64;
    log.attempts = attempts;
    log.error = Some(msg.clone());
    let attempt_count = log.attempts.len().to_string();
    state.enqueue_log(log);

    let mut headers = vec![
        ("x-gateway-attempts", attempt_count),
        ("x-request-id", request_id),
    ];
    if status == 429 {
        let retry_after = last_failure.as_ref().and_then(|failure| {
            if failure.cls.action != ErrorAction::RateLimited {
                return None;
            }
            upstream_retry_after(failure.headers.as_ref()?)
        });
        if let Some(seconds) = retry_after {
            headers.push(("retry-after", seconds.to_string()));
        }
    }
    error_response(format, status, &msg, err_type, &headers)
}

fn is_pending_queue_rejection(status: u16, reason: &str) -> bool {
    status == 429
        && reason
            .get(..PENDING_QUEUE_MESSAGE.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(PENDING_QUEUE_MESSAGE))
}

fn pending_queue_retry_delay(
    queue_retries: u32,
    base_backoff_ms: u64,
    jitter_ms: u64,
    retry_after_s: Option<i64>,
    keep_retrying: bool,
) -> Option<Duration> {
    if !keep_retrying && queue_retries >= PENDING_QUEUE_RETRIES {
        return None;
    }
    let shift = queue_retries.min(3);
    let backoff_ms = base_backoff_ms
        .clamp(500, 1_000)
        .saturating_mul(1u64 << shift)
        .min(PENDING_QUEUE_MAX_BACKOFF_MS);
    let delay = Duration::from_millis(backoff_ms.saturating_add(jitter_ms))
        .max(Duration::from_secs(retry_after_s.unwrap_or(0).max(0) as u64));
    if !keep_retrying && delay > Duration::from_secs(PENDING_QUEUE_MAX_DELAY_SECS) {
        return None;
    }
    Some(delay)
}

fn upstream_retry_after(headers: &HeaderMap) -> Option<i64> {
    let value = headers.get("retry-after")?.to_str().ok()?;
    parse_retry_after(Some(value), chrono::Utc::now().timestamp())
}

async fn apply_jittered_backoff(
    attempt_num: usize,
    base_ms: u64,
    min_delay: Duration,
    deadline: Instant,
) -> bool {
    let shift = attempt_num.saturating_sub(1).min(4) as u32;
    let cap = (base_ms.saturating_mul(1u64 << shift)).min(2_000);
    let low = cap / 2;
    let sleep_ms = {
        let mut rng = rand::thread_rng();
        rng.gen_range(low..=cap)
    };
    let dur = Duration::from_millis(sleep_ms).max(min_delay);
    let remaining = deadline.saturating_duration_since(Instant::now());
    if dur >= remaining {
        return false;
    }
    if !dur.is_zero() {
        tokio::time::sleep(dur).await;
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn stream_response_to_client<S>(
    state: AppState,
    provider: &Provider,
    status: u16,
    upstream_headers: &HeaderMap,
    head: Bytes,
    rest: Option<S>,
    mut log: RequestLogEntry,
    started: Instant,
    config: Arc<ConfigSnapshot>,
    resolution: PriceResolution,
    target_format: WireFormat,
    idle_timeout: Duration,
    permit: KeyPermit,
    mut spend_guard: Option<UnknownSpendGuard>,
) -> Response
where
    S: futures_util::Stream<Item = Result<Bytes, reqwest::Error>> + Send + Unpin + 'static,
{
    let parse_usage = provider.parse_usage;
    let extra = [
        ("x-gateway-provider", provider.name.clone()),
        ("x-gateway-attempts", log.attempts.len().to_string()),
        ("x-gateway-overhead-ms", log.gateway_overhead_ms.to_string()),
        ("x-request-id", log.request_id.clone()),
        ("cache-control", "no-cache, no-transform".to_string()),
        ("x-accel-buffering", "no".to_string()),
    ];
    let mut client_headers = build_client_headers(upstream_headers, &extra);
    client_headers.insert(
        axum::http::header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream; charset=utf-8"),
    );

    // Bounded channel provides natural backpressure without buffering full responses in RAM.
    // If Axum drops the Body stream, the producer observes the closed receiver, drops the upstream
    // stream, and completes request accounting promptly.
    let (tx, mut rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(16);

    tokio::spawn(async move {
        let mut tap = if parse_usage {
            Some(UsageTap::new(target_format))
        } else {
            None
        };

        let mut stream_err: Option<String> = None;

        if !head.is_empty() {
            if let Some(ref mut t) = tap {
                t.feed_sse_bytes(&head);
            }
            if tx.send(Ok(head)).await.is_err() {
                stream_err = Some("client disconnected".to_string());
            }
        }

        if stream_err.is_none() {
            if let Some(mut upstream_stream) = rest {
                loop {
                    let next = tokio::select! {
                        _ = tx.closed() => {
                            stream_err = Some("client disconnected".to_string());
                            break;
                        }
                        next = tokio::time::timeout(idle_timeout, upstream_stream.next()) => next,
                    };
                    match next {
                        Err(_) => {
                            let msg = format!(
                                "stream idle timeout after {} ms",
                                idle_timeout.as_millis()
                            );
                            stream_err = Some(msg.clone());
                            let _ = tx
                                .send(Err(std::io::Error::new(std::io::ErrorKind::TimedOut, msg)))
                                .await;
                            break;
                        }
                        Ok(None) => break,
                        Ok(Some(Err(e))) => {
                            let msg = format!("stream interrupted: {e}");
                            stream_err = Some(msg.clone());
                            let _ = tx.send(Err(std::io::Error::other(msg))).await;
                            break;
                        }
                        Ok(Some(Ok(chunk))) => {
                            if let Some(ref mut t) = tap {
                                t.feed_sse_bytes(&chunk);
                            }
                            if tx.send(Ok(chunk)).await.is_err() {
                                stream_err = Some("client disconnected".to_string());
                                break;
                            }
                        }
                    }
                }
            }
        }

        if let Some(ref mut t) = tap {
            t.finish_sse();
            log.input_tokens = t.usage.input;
            log.output_tokens = t.usage.output;
            log.cache_tokens = t.usage.cache;
            log.cache_write_tokens = t.usage.cache_write;
            let effective_usage = if t.has_final_usage {
                t.usage.clone()
            } else {
                TokenUsage::default()
            };
            let priced = price_usage(
                &config.prices,
                &resolution,
                target_format.as_str(),
                &effective_usage,
            );
            log.cost_nano_usd = priced.cost_nano_usd;
            log.cost_reason = priced.cost_reason;
            log.priced_model = priced.priced_model;
            log.price_match_type = Some(priced.price_match_type.as_str().to_string());
            log.price_tier_threshold_tokens = priced.price_tier_threshold_tokens;
            log.cache_read_savings_nano_usd = priced.cache_read_savings_nano_usd;
        }
        log.latency_ms = started.elapsed().as_millis() as i64;
        if let Some(err) = stream_err {
            log.error = Some(err);
        }
        // The producer already outlives the HTTP handler. Keep the sender
        // open until the decision is published, but release the upstream slot.
        drop(permit);
        state.complete_request(log).await;
        if let Some(guard) = &mut spend_guard {
            guard.disarm();
        }
    });

    let body_stream = async_stream::stream! {
        while let Some(item) = rx.recv().await {
            yield item;
        }
    };

    let status_code = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
    let mut res = Response::new(Body::from_stream(body_stream));
    *res.status_mut() = status_code;
    *res.headers_mut() = client_headers;
    if !res
        .headers()
        .contains_key(HeaderName::from_static("x-accel-buffering"))
    {
        res.headers_mut().insert(
            HeaderName::from_static("x-accel-buffering"),
            HeaderValue::from_static("no"),
        );
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::crypto::sha256_hex;
    use crate::db::models::{GatewayKey, Settings};
    use crate::db::{init_pool, ConfigSnapshot};
    use crate::domain::pricing::PriceIndex;
    use std::collections::BTreeMap;
    use tempfile::TempDir;

    #[test]
    fn pending_queue_rejection_matches_only_429_prefix() {
        assert!(is_pending_queue_rejection(
            429,
            "Too many pending requests, please retry later"
        ));
        assert!(is_pending_queue_rejection(429, "too many pending requests"));
        assert!(!is_pending_queue_rejection(
            429,
            "Requests per minute exceeded"
        ));
        assert!(!is_pending_queue_rejection(
            500,
            "Too many pending requests, please retry later"
        ));
    }

    #[test]
    fn pending_queue_retry_delay_respects_mode_and_caps_backoff() {
        assert_eq!(
            pending_queue_retry_delay(0, 200, 50, None, false),
            Some(Duration::from_millis(550))
        );
        assert_eq!(
            pending_queue_retry_delay(1, 200, 50, None, false),
            Some(Duration::from_millis(1_050))
        );
        assert_eq!(pending_queue_retry_delay(2, 200, 50, None, false), None);
        assert_eq!(
            pending_queue_retry_delay(0, 200, 50, Some(1), false),
            Some(Duration::from_secs(1))
        );
        assert_eq!(
            pending_queue_retry_delay(0, 200, 50, Some(120), false),
            None
        );

        assert_eq!(
            pending_queue_retry_delay(2, 200, 50, None, true),
            Some(Duration::from_millis(2_050))
        );
        assert_eq!(
            pending_queue_retry_delay(50, 200, 50, None, true),
            Some(Duration::from_millis(2_050))
        );
        assert_eq!(
            pending_queue_retry_delay(5, 200, 50, Some(10), true),
            Some(Duration::from_secs(10))
        );
    }

    #[test]
    fn pending_unknown_cost_blocks_only_capped_gateway_keys() {
        let capped_token = "sk-gw-test-pending-capped";
        let uncapped_token = "sk-gw-test-pending-uncapped";
        let capped = GatewayKey {
            id: 7,
            name: "pending-capped".to_string(),
            key_hash: sha256_hex(capped_token),
            key_prefix: "sk-gw-".to_string(),
            route_id: None,
            model_map: BTreeMap::new(),
            rpm_limit: None,
            max_concurrency: None,
            spend_limit_nano_usd: Some(1_000_000),
            spend_total_nano_usd: 0,
            enabled: true,
            disabled_reason: None,
            last_used_at: None,
            created_at: 0,
        };
        let uncapped = GatewayKey {
            id: 8,
            name: "pending-uncapped".to_string(),
            key_hash: sha256_hex(uncapped_token),
            key_prefix: "sk-gw-".to_string(),
            route_id: None,
            model_map: BTreeMap::new(),
            rpm_limit: None,
            max_concurrency: None,
            spend_limit_nano_usd: None,
            spend_total_nano_usd: 0,
            enabled: true,
            disabled_reason: None,
            last_used_at: None,
            created_at: 0,
        };
        let config = ConfigSnapshot {
            version: 1,
            providers: HashMap::new(),
            keys_by_provider: HashMap::new(),
            routes: vec![],
            rules: vec![],
            gateway_keys: [capped, uncapped].into_iter().collect(),
            settings: Settings::default(),
            prices: PriceIndex::default(),
        };
        let runtime = RuntimeState::new(config.clone());
        let mut capped_headers = HeaderMap::new();
        capped_headers.insert("x-api-key", HeaderValue::from_static(capped_token));
        let mut uncapped_headers = HeaderMap::new();
        uncapped_headers.insert("x-api-key", HeaderValue::from_static(uncapped_token));
        assert!(authenticate_gateway_key(
            &capped_headers,
            &config,
            &runtime,
            WireFormat::OpenAiChat
        )
        .is_ok());

        runtime.pending_unknown_costs.insert(7, "cancelled".into());
        runtime.pending_unknown_costs.insert(8, "cancelled".into());
        let Err(response) =
            authenticate_gateway_key(&capped_headers, &config, &runtime, WireFormat::OpenAiChat)
        else {
            panic!("pending unknown cost should reject a capped gateway key");
        };
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert!(authenticate_gateway_key(
            &uncapped_headers,
            &config,
            &runtime,
            WireFormat::OpenAiChat
        )
        .is_ok());
    }

    #[tokio::test]
    async fn detached_request_accounting_survives_waiting_on_state_lock() {
        let dir = TempDir::new().unwrap();
        let cfg = AppConfig::for_test(
            dir.path().join("accounting-test.db"),
            "test-encryption-key-material-32bytes!",
            "unused-test-password-hash",
        );
        let pool = init_pool(&cfg.database_path, 4).await.unwrap();
        let key_hash = sha256_hex("sk-gw-accounting-test");
        let key_id = sqlx::query(
            "INSERT INTO gateway_keys (name, key_hash, key_prefix, spend_limit_nano_usd)
             VALUES ('accounting', ?, 'sk-gw-', 50)",
        )
        .bind(key_hash)
        .execute(&pool)
        .await
        .unwrap()
        .last_insert_rowid();
        let (state, _) = AppState::new(cfg, pool).await.unwrap();
        let state_lock = state.gateway_key_state_lock.lock().await;

        let entry = RequestLogEntry {
            ts: now_ms(),
            request_id: "cancelled-client-accounting".to_string(),
            gateway_key_id: Some(key_id),
            upstream_completed: true,
            unknown_upstream_cost: false,
            route_id: None,
            format: "openai-chat".to_string(),
            path: "/v1/chat/completions".to_string(),
            model: Some("gpt-4o".to_string()),
            upstream_model: Some("gpt-4o".to_string()),
            provider_id: None,
            key_id: None,
            status: 200,
            stream: false,
            latency_ms: 10,
            gateway_overhead_ms: 0,
            upstream_ttfb_ms: Some(5),
            ttfb_ms: Some(5),
            input_tokens: Some(1),
            output_tokens: Some(1),
            cache_tokens: None,
            cache_write_tokens: None,
            cost_nano_usd: Some(100),
            cost_reason: None,
            priced_model: Some("gpt-4o".to_string()),
            price_match_type: Some("exact".to_string()),
            price_tier_threshold_tokens: None,
            cache_read_savings_nano_usd: None,
            failovers: 0,
            attempts: vec![],
            error: None,
        };
        let spend_guard = Some(UnknownSpendGuard::new(&state, key_id, &entry.request_id));
        drop(spawn_request_completion(state.clone(), entry, spend_guard));
        tokio::task::yield_now().await;
        drop(state_lock);

        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let key_state: (i64, i64, Option<String>) = sqlx::query_as(
                    "SELECT enabled, spend_total_nano_usd, disabled_reason
                     FROM gateway_keys WHERE id = ?",
                )
                .bind(key_id)
                .fetch_one(&state.db)
                .await
                .unwrap();
                if key_state == (0, 100, Some("spend_limit".to_string())) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("detached accounting should persist spend after the client task is dropped");
    }
}
