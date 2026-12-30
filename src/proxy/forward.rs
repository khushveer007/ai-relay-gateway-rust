use crate::crypto::{decrypt_secret, sha256_hex};
use crate::db::models::{now_ms, Attempt, ErrorAction, GatewayKey, KeyStatePatch, KeyStatus, KeyStrategy, Provider, RequestLogEntry, WireFormat};
use crate::db::ConfigSnapshot;
use crate::domain::error_rules::{classify, is_per_request_balance_shortfall, parse_retry_after, Classification};
use crate::domain::model_map::map_model;
use crate::domain::pricing::{price_usage, resolve_price, TokenUsage};
use crate::domain::routing::{candidate_providers, mapped_provider, resolve_gateway_model, resolve_route, target_format};
use crate::domain::runtime::{acquire_slot, patch_for_action, KeyPermit, RuntimeState};
use crate::proxy::formats::{
    build_client_headers, build_upstream_headers, build_upstream_url, detect_format, disable_request_streaming, error_response, extract_client_tokens, extract_request_model,
    replace_request_model_bytes, translate_request_if_needed, ResponseMetadata,
};
use crate::proxy::sse::{peek_sse_stream, synthesize_sse, PeekOutcome, ResponseContextTap, UsageTap, MAX_RESPONSE_CONTEXT_IDS, MAX_RESPONSE_CONTEXT_ID_LENGTH};
use crate::security::validate_upstream_url;
use crate::state::AppState;
use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, Method, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use futures_util::StreamExt;
use rand::Rng;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

const HARD_ATTEMPT_CAP: usize = 40;
const BUSY_SLOT_GRACE: Duration = Duration::from_millis(150);
const PENDING_QUEUE_MESSAGE: &str = "too many pending requests";
const PENDING_QUEUE_RETRIES: u32 = 2;
const PENDING_QUEUE_MAX_BACKOFF_MS: u64 = 2_000;
const PENDING_QUEUE_MAX_DELAY_SECS: u64 = 5;

fn has_response_affinity_request_marker(bytes: &[u8]) -> bool {
    [b"\"previous_response_id\"".as_slice(), b"\"agent_message\"", b"\"encrypted_content\"", b"\"item_reference\""]
        .iter()
        .any(|marker| bytes.windows(marker.len()).any(|window| window == *marker))
}
fn has_response_output_context_marker(bytes: &[u8]) -> bool {
    [b"\"agent_message\"".as_slice(), b"\"encrypted_content\"", b"\"item_reference\""].iter().any(|marker| bytes.windows(marker.len()).any(|window| window == *marker))
}
#[derive(Default)]
struct ResponsesAffinityRequest {
    context_ids: Vec<String>,
    previous_response_ids: Vec<String>,
}
impl ResponsesAffinityRequest {
    fn push_token(&mut self, token: String) {
        if self.context_ids.len() == MAX_RESPONSE_CONTEXT_IDS {
            self.context_ids.remove(0);
        }
        self.context_ids.push(token);
    }
    fn push_previous_response(&mut self, value: String) {
        if self.previous_response_ids.len() == MAX_RESPONSE_CONTEXT_IDS {
            self.previous_response_ids.remove(0);
        }
        self.previous_response_ids.push(format!("response_id:{value}"));
    }
    fn context_ids(mut self) -> Vec<String> {
        self.context_ids.append(&mut self.previous_response_ids);
        self.context_ids
    }
}

#[derive(Default)]
struct ContextText(Option<String>);
impl<'de> serde::Deserialize<'de> for ContextText {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(ContextTextVisitor)
    }
}
struct ContextTextVisitor;
impl<'de> serde::de::Visitor<'de> for ContextTextVisitor {
    type Value = ContextText;
    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("a string or another JSON value")
    }
    fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
        Ok(ContextText((!value.is_empty() && value.len() <= MAX_RESPONSE_CONTEXT_ID_LENGTH).then(|| value.to_string())))
    }
    fn visit_string<E: serde::de::Error>(self, value: String) -> Result<Self::Value, E> {
        Ok(ContextText(if !value.is_empty() && value.len() <= MAX_RESPONSE_CONTEXT_ID_LENGTH { Some(value) } else { None }))
    }
    fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
        Ok(ContextText::default())
    }
    fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
        Ok(ContextText::default())
    }
    fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
        Ok(ContextText::default())
    }
    fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
        Ok(ContextText::default())
    }
    fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
        Ok(ContextText::default())
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {}
        Ok(ContextText::default())
    }
    fn visit_map<M: serde::de::MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        while map.next_key::<serde::de::IgnoredAny>()?.is_some() {
            map.next_value::<serde::de::IgnoredAny>()?;
        }
        Ok(ContextText::default())
    }
}

#[derive(Default)]
struct ContextHash(Option<String>);
impl<'de> serde::Deserialize<'de> for ContextHash {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(ContextHashVisitor)
    }
}
struct ContextHashVisitor;
impl<'de> serde::de::Visitor<'de> for ContextHashVisitor {
    type Value = ContextHash;
    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("encrypted content")
    }
    fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
        Ok(ContextHash((!value.is_empty()).then(|| format!("encrypted_sha256:{}", crate::crypto::sha256_hex(value)))))
    }
    fn visit_string<E: serde::de::Error>(self, value: String) -> Result<Self::Value, E> {
        Ok(ContextHash((!value.is_empty()).then(|| format!("encrypted_sha256:{}", crate::crypto::sha256_hex(&value)))))
    }
    fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
        Ok(ContextHash::default())
    }
    fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
        Ok(ContextHash::default())
    }
    fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
        Ok(ContextHash::default())
    }
    fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
        Ok(ContextHash::default())
    }
    fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
        Ok(ContextHash::default())
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {}
        Ok(ContextHash::default())
    }
    fn visit_map<M: serde::de::MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        while map.next_key::<serde::de::IgnoredAny>()?.is_some() {
            map.next_value::<serde::de::IgnoredAny>()?;
        }
        Ok(ContextHash::default())
    }
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum ContextData<'a> {
    #[serde(borrow)]
    Text(std::borrow::Cow<'a, str>),
    Other(serde::de::IgnoredAny),
}

#[derive(Default)]
struct ResponseContextItems {
    context_ids: Vec<String>,
    sensitive: bool,
}
impl ResponseContextItems {
    fn push_token(&mut self, token: String) {
        if self.context_ids.len() == MAX_RESPONSE_CONTEXT_IDS {
            self.context_ids.remove(0);
        }
        self.context_ids.push(token);
    }
    fn push(&mut self, field: &str, value: String) {
        if value.is_empty() || value.len() > MAX_RESPONSE_CONTEXT_ID_LENGTH {
            return;
        }
        let namespace = if field == "id" { "item_id" } else { field };
        self.push_token(format!("{namespace}:{value}"));
    }
}
impl<'de> serde::Deserialize<'de> for ResponseContextItems {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(ResponseContextItemsVisitor)
    }
}
struct ResponseContextItemsVisitor;
impl<'de> serde::de::Visitor<'de> for ResponseContextItemsVisitor {
    type Value = ResponseContextItems;
    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("Responses input or output items")
    }
    fn visit_map<M: serde::de::MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        let mut ids = Vec::new();
        let mut nested = ResponseContextItems::default();
        let mut kind = None;
        let mut encrypted_data = None;
        while let Some(field) = map.next_key::<String>()? {
            match field.as_str() {
                "id" | "call_id" => {
                    if let Some(value) = map.next_value::<ContextText>()?.0 {
                        ids.push((field, value));
                    }
                }
                "type" => kind = map.next_value::<ContextText>()?.0,
                "encrypted_content" => {
                    if let Some(hash) = map.next_value::<ContextHash>()?.0 {
                        nested.sensitive = true;
                        nested.push_token(hash);
                    }
                }
                "data" => match map.next_value::<ContextData<'de>>()? {
                    ContextData::Text(value) => encrypted_data = Some(value),
                    ContextData::Other(_) => {}
                },
                _ => {
                    let child = map.next_value::<ResponseContextItems>()?;
                    nested.sensitive |= child.sensitive;
                    for id in child.context_ids {
                        if nested.context_ids.len() == MAX_RESPONSE_CONTEXT_IDS {
                            nested.context_ids.remove(0);
                        }
                        nested.context_ids.push(id);
                    }
                }
            }
        }
        if kind.as_deref() == Some("encrypted_content") {
            if let Some(data) = encrypted_data.filter(|value| !value.is_empty()) {
                nested.push_token(format!("encrypted_sha256:{}", crate::crypto::sha256_hex(data.as_ref())));
                nested.sensitive = true;
            }
        }
        let sensitive = nested.sensitive || matches!(kind.as_deref(), Some("agent_message" | "item_reference"));
        if sensitive {
            for (field, value) in ids {
                nested.push(&field, value);
            }
        }
        nested.sensitive = sensitive;
        Ok(nested)
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut items = ResponseContextItems::default();
        while let Some(child) = seq.next_element::<ResponseContextItems>()? {
            items.sensitive |= child.sensitive;
            for id in child.context_ids {
                if items.context_ids.len() == MAX_RESPONSE_CONTEXT_IDS {
                    items.context_ids.remove(0);
                }
                items.context_ids.push(id);
            }
        }
        Ok(items)
    }
    fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
        Ok(ResponseContextItems::default())
    }
    fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
        Ok(ResponseContextItems::default())
    }
    fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
        Ok(ResponseContextItems::default())
    }
    fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
        Ok(ResponseContextItems::default())
    }
    fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
        Ok(ResponseContextItems::default())
    }
    fn visit_string<E: serde::de::Error>(self, _: String) -> Result<Self::Value, E> {
        Ok(ResponseContextItems::default())
    }
    fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
        Ok(ResponseContextItems::default())
    }
}

impl<'de> serde::Deserialize<'de> for ResponsesAffinityRequest {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(ResponsesAffinityVisitor)
    }
}
struct ResponsesAffinityVisitor;
impl<'de> serde::de::Visitor<'de> for ResponsesAffinityVisitor {
    type Value = ResponsesAffinityRequest;
    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("an OpenAI Responses request")
    }
    fn visit_map<M: serde::de::MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        let mut request = ResponsesAffinityRequest::default();
        while let Some(field) = map.next_key::<String>()? {
            match field.as_str() {
                "previous_response_id" => {
                    if let Some(value) = map.next_value::<ContextText>()?.0 {
                        request.push_previous_response(value);
                    }
                }
                "input" | "output" => {
                    let items = map.next_value::<ResponseContextItems>()?;
                    for context_id in items.context_ids {
                        request.push_token(context_id);
                    }
                }
                _ => {
                    map.next_value::<serde::de::IgnoredAny>()?;
                }
            }
        }
        Ok(request)
    }
}
#[derive(Default, serde::Deserialize)]
struct ResponsesAffinityResponse {
    #[serde(default)]
    output: ResponseContextItems,
}
impl ResponsesAffinityResponse {
    fn context_ids(self) -> Vec<String> {
        self.output.context_ids
    }
}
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
        Self { state: state.clone(), gateway_key_id, request_id: request_id.to_owned(), armed: true }
    }
    async fn complete(mut self, entry: RequestLogEntry) {
        self.state.complete_request(entry).await;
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
        let is_capped = state.runtime.config.load().gateway_keys.by_id.get(&gateway_key_id).is_some_and(|key| key.spend_limit_nano_usd.is_some());
        if !is_capped {
            return;
        }
        // Drop cannot await SQLite. Block admission first, even while another request or configuration reload owns the state lock.
        let request_id = std::mem::take(&mut self.request_id);
        state.runtime.pending_unknown_costs.insert(gateway_key_id, request_id.clone());
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let _guard = state.gateway_key_state_lock.lock().await;
                if state.runtime.pending_unknown_costs.get(&gateway_key_id).is_some_and(|pending| *pending == request_id) {
                    state.persist_unknown_cost(gateway_key_id, &request_id).await;
                }
            });
        }
    }
}

impl Drop for GatewayConcurrencyGuard {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::AcqRel);
    }
}
fn authenticate_gateway_key(headers: &HeaderMap, config: &ConfigSnapshot, runtime: &RuntimeState, format: WireFormat) -> Result<GatewayKey, Response> {
    let tokens = extract_client_tokens(headers);
    if tokens.is_empty() {
        return Err(error_response(format, 401, "Missing gateway key. Send it as \"Authorization: Bearer sk-gw-…\" or \"x-api-key\".", "authentication_error", &[]));
    }
    let mut spending_error = None;
    for token in tokens {
        let hash = sha256_hex(&token);
        if let Some(gk) = config.gateway_keys.get(&hash) {
            let pending_unknown_cost =
                gk.spend_limit_nano_usd.is_some() && runtime.pending_unknown_costs.contains_key(&gk.id) && gk.disabled_reason.as_deref() != Some("manual");
            if gk.enabled && !pending_unknown_cost {
                return Ok(gk);
            }
            let reason = if pending_unknown_cost { Some("unknown_cost") } else { gk.disabled_reason.as_deref() };
            let (code, message) = match reason {
                Some("spend_limit") => ("spending_limit_reached", "Gateway key lifetime spend cap reached."),
                Some("unknown_cost") => ("spend_unknown", "Gateway key disabled because a completed upstream request had unknown spend."),
                _ => continue,
            };
            spending_error = Some(error_response(format, 403, message, code, &[]));
        }
    }
    Err(spending_error.unwrap_or_else(|| error_response(format, 401, "Invalid or disabled gateway key.", "authentication_error", &[])))
}

/// `GET /v1/models`: merged OpenAI + Anthropic compatible model list reachable by the caller's gateway key.
pub async fn handle_models(State(state): State<AppState>, req: Request<Body>) -> Response {
    let format = detect_format(req.uri().path());
    let config = state.runtime.config.load_full();
    let gk = match authenticate_gateway_key(req.headers(), &config, &state.runtime, format) {
        Ok(gk) => gk,
        Err(res) => return res,
    };
    let mut seen = HashSet::new();
    let mut data = Vec::new();
    let mut add = |id: &str, owner: &str| {
        if seen.insert(id.to_owned()) {
            data.push(json!({"id": id, "object": "model", "type": "model", "display_name": id,
                "created": 0, "created_at": "1970-01-01T00:00:00Z", "owned_by": owner,}));
        }
    };
    let enabled = |pid| config.providers.get(pid).filter(|p| p.enabled);
    for (model, target) in &gk.model_map {
        if !model.contains(['*', '?']) {
            if let Some(provider) = enabled(&target.provider_id) {
                add(model, &provider.name);
            }
        }
    }
    for route in config.routes.iter().filter(|r| gk.route_id.is_none_or(|id| id == r.id)) {
        for provider in route.provider_ids.iter().filter_map(enabled) {
            let models = provider.model_map.keys().filter(|m| !m.contains(['*', '?']));
            for model in models.chain(&provider.models) {
                add(model, &provider.name);
            }
        }
    }
    let first_id = data.first().map(|model| &model["id"]);
    let last_id = data.last().map(|model| &model["id"]);
    axum::Json(json!({"object": "list", "data": data, "has_more": false, "first_id": first_id, "last_id": last_id,})).into_response()
}

/// Main `/v1/*` proxy handler supporting chat completions, responses, messages, count_tokens, streaming SSE,
/// key rotation, ordered provider failover, circuit breakers, retry budgets, and exact cost capture.
pub async fn handle_proxy(State(state): State<AppState>, req: Request<Body>) -> Response {
    let started_instant = Instant::now();
    let started_ms = now_ms();
    let request_id = uuid::Uuid::new_v4().to_string();
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let search = req.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
    let incoming_headers = req.headers().clone();
    let format = detect_format(&path);
    let config = state.runtime.config.load_full();
    let gk = match authenticate_gateway_key(&incoming_headers, &config, &state.runtime, format) {
        Ok(gk) => gk,
        Err(res) => return res,
    };
    // Per-gateway-key RPM rate limit
    if let Some(rpm) = gk.rpm_limit {
        if rpm > 0 && !state.gateway_rpm_limiter.check_and_record(&format!("gk:{}", gk.id), rpm as u32) {
            return error_response(format, 429, "Gateway key rate limit exceeded.", "rate_limit_error", &[("retry-after", "60".to_string())]);
        }
    }
    // Per-gateway-key concurrency guard
    let gateway_slot = if let Some(limit) = gk.max_concurrency.filter(|&n| n > 0) {
        let counter = state.runtime.gateway_in_flight.entry(gk.id).or_default().clone();
        if acquire_slot(&counter, limit as u32).is_none() {
            return error_response(format, 429, "Gateway key concurrency limit exceeded.", "rate_limit_error", &[]);
        }
        Some(GatewayConcurrencyGuard { counter })
    } else {
        None
    };
    state.runtime.total_requests.fetch_add(1, Ordering::Relaxed);
    if config.settings.retry_budget_percent > 0 {
        state.runtime.retry_budget.deposit_request(config.settings.retry_budget_percent);
    }
    let mut log = RequestLogEntry {
        ts: started_ms,
        request_id: request_id.clone(),
        gateway_key_id: Some(gk.id),
        format: format.as_str().to_string(),
        path: path.clone(),
        ..Default::default()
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
                return error_response(format, 413, "Request body exceeds maximum allowed size or could not be read.", "invalid_request_error", &[]);
            }
        }
    } else {
        None
    };
    let body_ready_instant = Instant::now();
    let (model, model_span) = if let Some(ref bytes) = raw_body {
        extract_request_model(bytes, incoming_headers.get(axum::http::header::CONTENT_TYPE).and_then(|value| value.to_str().ok()))
    } else {
        (None, None)
    };
    let response_affinity = if format == WireFormat::OpenAiResponses {
        let context_ids = raw_body
            .as_ref()
            .filter(|body| has_response_affinity_request_marker(body))
            .and_then(|body| serde_json::from_slice::<ResponsesAffinityRequest>(body).ok())
            .map(ResponsesAffinityRequest::context_ids)
            .unwrap_or_default();
        state.runtime.response_key_affinity(gk.id, &context_ids, now_ms())
    } else {
        None
    };
    log.model = model.clone();
    let mapped_target = model.as_deref().and_then(|model| resolve_gateway_model(&gk, model));
    let route = resolve_route(&config, &gk, model.as_deref());
    if route.is_none() && mapped_target.is_none() {
        log.status = 503;
        log.error = Some("no route configured".to_string());
        log.latency_ms = started_instant.elapsed().as_millis() as i64;
        state.enqueue_log(log);
        return error_response(format, 503, "No route configured. Create a default route in the dashboard.", "api_error", &[]);
    }
    log.route_id = route.map(|route| route.id);
    let mut candidates = if let Some(target) = mapped_target {
        mapped_provider(&config, target, format).into_iter().collect()
    } else {
        route.map(|route| candidate_providers(&config, route, format, model.as_deref())).unwrap_or_default()
    };
    if candidates.is_empty() {
        let msg = if mapped_target.is_some() {
            format!("No enabled mapped provider supports format \"{}\" for model \"{}\".", format.as_str(), model.as_deref().unwrap_or_default())
        } else {
            format!(
                "No enabled provider on route \"{}\" supports format \"{}\"{}.",
                route.map(|route| route.name.as_str()).unwrap_or_default(),
                format.as_str(),
                model.as_deref().map(|m| format!(" and model \"{m}\"")).unwrap_or_default()
            )
        };
        log.status = 503;
        log.error = Some(msg.clone());
        log.latency_ms = started_instant.elapsed().as_millis() as i64;
        state.enqueue_log(log);
        return error_response(format, 503, &msg, "api_error", &[]);
    }
    if let Some(affinity) = response_affinity {
        let can_continue = candidates.iter().any(|provider| {
            provider.id == affinity.provider_id
                && config
                    .keys_by_provider
                    .get(&provider.id)
                    .is_some_and(|keys| keys.iter().find(|key| key.id == affinity.key_id).is_some_and(|key| state.runtime.key_runtime(key).is_usable(now_ms())))
        });
        if !can_continue {
            let msg = "OpenAI Responses continuation requires its originating provider key. Start a new response if that key is unavailable.";
            log.status = StatusCode::CONFLICT.as_u16();
            log.error = Some(msg.to_string());
            log.latency_ms = started_instant.elapsed().as_millis() as i64;
            state.enqueue_log(log);
            return error_response(format, StatusCode::CONFLICT.as_u16(), msg, "invalid_request_error", &[]);
        }
        candidates.retain(|provider| provider.id == affinity.provider_id);
    }
    let max_attempts = (config.settings.max_attempts.clamp(1, HARD_ATTEMPT_CAP as i64)) as usize;
    let overall_deadline = started_instant + Duration::from_millis(config.settings.request_timeout_ms.max(5_000) as u64);
    let base_backoff_ms = config.settings.retry_base_backoff_ms.clamp(20, 5_000) as u64;
    let keep_retrying_pending = config.settings.keep_retrying_pending_requests;
    let enforce_retry_budget = config.settings.retry_budget_percent > 0;
    let mut attempts: Vec<Attempt> = Vec::new();
    let mut rate_limit_headers = None;
    let mut retry_budget_exhausted = false;
    let mut circuit_skipped = 0usize;
    let mut slots_busy = false;
    let mut waited_for_slot = false;
    let mut gateway_overhead_ms: i64 = 0;
    let mut processing_mark = body_ready_instant;
    let candidate_count = candidates.len();
    let mut prepared: Vec<Option<Option<PreparedProvider>>> = (0..candidate_count).map(|_| None).collect();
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
        slots_busy = false;
        'providers: for (provider_idx, provider) in candidates.iter().copied().enumerate() {
            if !provider_retryable[provider_idx] {
                continue 'providers;
            }
            let has_more_providers = provider_retryable.iter().skip(provider_idx + 1).any(|&eligible| eligible);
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
            let provider_keys = config.keys_by_provider.get(&provider.id).map(Vec::as_slice).unwrap_or(&[]);
            // Pinned Responses requests must not advance the provider's key rotation cursor.
            let mut ordered_keys = response_affinity.map_or_else(
                || state.runtime.select_keys(provider, provider_keys, now),
                |affinity| provider_keys.iter().filter(|key| key.id == affinity.key_id && state.runtime.key_runtime(key).is_usable(now)).cloned().collect(),
            );
            if ordered_keys.is_empty() {
                continue 'providers;
            }
            if round > 0 && provider.key_strategy == KeyStrategy::Sequential && ordered_keys.len() > 1 {
                let rot = round % ordered_keys.len();
                ordered_keys.rotate_left(rot);
            }
            // Compute target format, mapped model, rewritten body, and SSRF check once per provider.
            if prepared[provider_idx].is_none() {
                let target_format = target_format(provider, format).unwrap_or(format);
                let upstream_model = model.as_deref().map(|m| mapped_target.map(|target| target.model.clone()).unwrap_or_else(|| map_model(provider, m)));
                let mut upstream_body = raw_body.as_ref().map(|bytes| match upstream_model.as_deref().filter(|um| Some(*um) != model.as_deref()) {
                    Some(um) => replace_request_model_bytes(bytes, model_span, um),
                    None => bytes.clone(),
                });
                let mut upstream_path = path.clone();
                if let Some((translated_path, body)) = upstream_body.as_ref().and_then(|b| translate_request_if_needed(format, target_format, &path, b)) {
                    upstream_path = translated_path;
                    upstream_body = Some(body);
                }
                let rewritten = upstream_body.as_ref().filter(|_| !provider.supports_streaming).and_then(|b| disable_request_streaming(b, target_format));
                let forced_non_stream = rewritten.is_some();
                let upstream_body = rewritten.or(upstream_body);
                let upstream_url = build_upstream_url(&provider.base_url, &upstream_path, &search);
                if let Err(err) = validate_upstream_url(&upstream_url, state.config.allow_private_upstreams) {
                    tracing::warn!(provider = %provider.name, error = %err, "SSRF check blocked provider URL");
                    prepared[provider_idx] = Some(None);
                } else {
                    prepared[provider_idx] = Some(Some(PreparedProvider { target_format, upstream_model, upstream_body, upstream_url, forced_non_stream }));
                }
            }
            let Some(prep) = prepared[provider_idx].as_ref().and_then(Option::as_ref) else { continue 'providers };
            let target_format = prep.target_format;
            let upstream_model = &prep.upstream_model;
            let upstream_body = &prep.upstream_body;
            let upstream_url = &prep.upstream_url;
            let key_count = ordered_keys.len();
            let mut keys = ordered_keys.into_iter().enumerate().map(|(idx, key)| (idx, key, 0));
            let mut retry_key = None;
            while let Some((key_idx, key, queue_retries)) = retry_key.take().or_else(|| keys.next()) {
                let has_more_keys = key_idx + 1 < key_count;
                let unlimited_queue_retry = keep_retrying_pending && queue_retries > 0;
                if (!unlimited_queue_retry && attempts.len() >= max_attempts) || Instant::now() >= overall_deadline {
                    break 'rounds;
                }
                let kr = state.runtime.key_runtime(&key);
                if !kr.is_usable(now_ms()) {
                    continue;
                }
                // Acquire per-key concurrency permit (released automatically when dropped or stream ends)
                let key_conc_limit = key.max_concurrency.unwrap_or(provider.max_concurrency).max(0) as u32;
                let Some(permit) = kr.try_acquire(key_conc_limit) else {
                    slots_busy = true;
                    continue;
                };
                let mut attempt_record = Attempt {
                    provider_id: provider.id,
                    provider: provider.name.clone(),
                    key_id: key.id,
                    key: if key.alias.is_empty() { key.key_hint.clone() } else { key.alias.clone() },
                    model: upstream_model.clone().or_else(|| model.clone()).unwrap_or_default(),
                    status: 0,
                    action: "OK".to_string(),
                    reason: None,
                    ms: 0,
                };
                let Ok(api_key) = decrypt_secret(&key.key_enc, state.config.encryption_key.as_str()) else {
                    let reason = "cannot decrypt key (ENCRYPTION_KEY changed?)".to_string();
                    attempt_record.action = ErrorAction::InvalidKey.as_str().to_string();
                    attempt_record.reason = Some(reason);
                    attempts.push(attempt_record);
                    rate_limit_headers = None;
                    continue;
                };
                if enforce_retry_budget && !attempts.is_empty() && !unlimited_queue_retry && !state.runtime.retry_budget.try_consume_retry() {
                    if queue_retries > 0 {
                        continue;
                    }
                    retry_budget_exhausted = true;
                    break 'rounds;
                }
                let mut upstream_headers = build_upstream_headers(&incoming_headers, target_format, api_key.as_str(), &provider.extra_headers);
                if prep.forced_non_stream && !provider.extra_headers.keys().any(|k| k.eq_ignore_ascii_case("accept")) {
                    upstream_headers.insert(axum::http::header::ACCEPT, HeaderValue::from_static("application/json"));
                }
                let attempt_started = Instant::now();
                gateway_overhead_ms += processing_mark.elapsed().as_millis() as i64;
                let remaining_deadline = overall_deadline.saturating_duration_since(Instant::now());
                let provider_timeout = Duration::from_millis(provider.timeout_ms.clamp(1_000, 300_000) as u64);
                let req_timeout = remaining_deadline.min(provider_timeout);
                let mut req_builder = state.upstream.http().request(method.clone(), upstream_url).headers(upstream_headers);
                if let Some(ref b) = upstream_body {
                    req_builder = req_builder.body(b.clone());
                }
                round_made_attempt = true;
                let result = send_attempt(req_builder, req_timeout, attempt_started, &mut attempt_record, &config, prep.forced_non_stream).await;
                let failure = match result {
                    Err(failure) => *failure,
                    Ok((up_headers, upstream_ttfb_ms, reply)) => {
                        let ttfb_ms = started_instant.elapsed().as_millis() as i64;
                        let status = attempt_record.status;
                        log.key_id = Some(key.id);
                        attempts.push(attempt_record);
                        if let Some(cp) = circuit_permit.take() {
                            cp.record_success(upstream_ttfb_ms as f64);
                        }
                        if kr.health().status != KeyStatus::Active {
                            let st = state.clone();
                            let key_for_patch = key.clone();
                            tokio::spawn(async move {
                                let _ = st.apply_key_patch(&key_for_patch, KeyStatePatch::active(), false).await;
                            });
                        }
                        log.upstream_completed = true;
                        log.provider_id = Some(provider.id);
                        log.upstream_model = upstream_model.clone();
                        log.status = status;
                        log.gateway_overhead_ms = gateway_overhead_ms;
                        log.upstream_ttfb_ms = Some(upstream_ttfb_ms);
                        log.ttfb_ms = Some(ttfb_ms);
                        log.failovers = attempts.len().saturating_sub(1) as i64;
                        log.attempts = attempts;
                        let mut headers = build_client_headers(
                            &up_headers,
                            &[
                                ("x-gateway-provider", provider.name.clone()),
                                ("x-gateway-attempts", log.attempts.len().to_string()),
                                ("x-gateway-overhead-ms", gateway_overhead_ms.to_string()),
                                ("x-request-id", request_id.clone()),
                            ],
                        );
                        let guard = UnknownSpendGuard::new(&state, gk.id, &request_id);
                        let (body, streaming) = match reply {
                            Reply::Stream { head, rest } => {
                                log.stream = true;
                                let slots = (permit, gateway_slot);
                                let body = stream_response_to_client(
                                    provider,
                                    head,
                                    rest,
                                    log,
                                    started_instant,
                                    config.clone(),
                                    target_format,
                                    state.runtime.clone(),
                                    gk.id,
                                    provider.id,
                                    key.id,
                                    slots,
                                    guard,
                                );
                                (body, true)
                            }
                            Reply::Buffered { bytes, metadata, object } => {
                                if target_format == WireFormat::OpenAiResponses {
                                    if let Some(response_id) = metadata.as_ref().and_then(|metadata| metadata.id.as_deref()) {
                                        if !response_id.is_empty() && response_id.len() <= MAX_RESPONSE_CONTEXT_ID_LENGTH {
                                            state.runtime.remember_response_key(gk.id, &format!("response_id:{response_id}"), provider.id, key.id, now_ms());
                                        }
                                    }
                                    if has_response_output_context_marker(&bytes) {
                                        if let Ok(response) = serde_json::from_slice::<ResponsesAffinityResponse>(&bytes) {
                                            for context_id in response.context_ids() {
                                                state.runtime.remember_response_key(gk.id, &context_id, provider.id, key.id, now_ms());
                                            }
                                        }
                                    }
                                }
                                let usage = metadata.filter(|_| provider.parse_usage).map(|m| m.usage(target_format, bytes.len())).unwrap_or_default();
                                record_usage(&mut log, &config, target_format, usage, true);
                                if path == "/v1/messages/count_tokens" {
                                    log.cost_nano_usd = Some(0);
                                    log.cost_reason = None;
                                }
                                let synthesized = object.and_then(|value| synthesize_sse(target_format, value));
                                let streaming = synthesized.is_some();
                                log.stream = streaming;
                                log.latency_ms = ttfb_ms;
                                // Finish accounting even if the client disconnects while SQLite is busy.
                                if let Err(err) = tokio::spawn(guard.complete(log)).await {
                                    tracing::error!(error = %err, %request_id, "request accounting task failed");
                                }
                                (Body::from(synthesized.unwrap_or(bytes)), streaming)
                            }
                        };
                        if streaming {
                            headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/event-stream; charset=utf-8"));
                            headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache, no-transform"));
                            headers.insert("x-accel-buffering", HeaderValue::from_static("no"));
                        }
                        let mut response = Response::new(body);
                        *response.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
                        *response.headers_mut() = headers;
                        return response;
                    }
                };
                // Release concurrency permit before backoff or failover
                drop(permit);
                attempt_record.action = failure.cls.action.as_str().to_string();
                attempt_record.reason = Some(failure.cls.reason.clone());
                attempts.push(attempt_record);
                let action = failure.cls.action;
                let reason = failure.cls.reason;
                let cooldown_s = failure.cls.cooldown_s;
                let fail_status = failure.status;
                rate_limit_headers = None;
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
                        let extra = [("x-gateway-provider", provider.name.clone()), ("x-gateway-attempts", log.attempts.len().to_string()), ("x-request-id", request_id)];
                        let client_headers = failure.headers.as_ref().map(|h| build_client_headers(h, &extra)).unwrap_or_else(|| {
                            let mut h = HeaderMap::new();
                            h.insert(axum::http::header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
                            h
                        });
                        let status_code = StatusCode::from_u16(log.status).unwrap_or(StatusCode::BAD_REQUEST);
                        state.enqueue_log(log);
                        let mut res = (status_code, failure.text).into_response();
                        *res.headers_mut() = client_headers;
                        return res;
                    }
                    ErrorAction::RateLimited if is_pending_queue_rejection(fail_status, &reason) => {
                        // The provider rejected admission to its queue. The key remains usable.
                        rate_limit_headers = failure.headers;
                        let retry_after = rate_limit_headers.as_ref().and_then(upstream_retry_after);
                        if keep_retrying_pending || attempts.len() < max_attempts {
                            let jitter_ms = rand::thread_rng().gen_range(0..=250);
                            if let Some(delay) = pending_queue_retry_delay(queue_retries, base_backoff_ms, jitter_ms, retry_after, keep_retrying_pending) {
                                if Instant::now() + delay < overall_deadline {
                                    tokio::time::sleep(delay).await;
                                    processing_mark = Instant::now();
                                    retry_key = Some((key_idx, key, queue_retries.saturating_add(1)));
                                    continue;
                                }
                            }
                        }
                    }
                    ErrorAction::Exhausted if is_per_request_balance_shortfall(&reason) || is_per_request_balance_shortfall(&failure.text) => {
                        // The upstream rejected this request's pre-hold/estimated cost while the
                        // key still has positive balance (e.g. `estimated ¥4.47, current ¥4.02`).
                        // Keep the key active for smaller requests and fail over to any other
                        // keys/providers. If another request is concurrently in flight on this key
                        // (holding temporary pre-deducted balance), retry across rounds until it settles.
                        if kr.in_flight.load(Ordering::Acquire) > 0 {
                            next_round_retryable[provider_idx] = true;
                            round_min_delay = round_min_delay.max(Duration::from_millis(base_backoff_ms));
                        }
                    }
                    ErrorAction::Exhausted | ErrorAction::InvalidKey => {
                        if let Some(patch) = patch_for_action(provider, action, &reason, cooldown_s, fail_status, now_ms()) {
                            // Apply immediately in-memory so concurrent requests skip this key without delay
                            kr.apply_patch(&patch, now_ms(), false);
                            let st = state.clone();
                            let k = key.clone();
                            tokio::spawn(async move {
                                let staged = patch.status == KeyStatus::Invalid;
                                let save = if staged { st.save_key_patch(&k, patch, now_ms(), false).await } else { st.apply_key_patch(&k, patch, false).await };
                                if let Err(err) = save {
                                    tracing::warn!(key_id = k.id, error = %err, "failed to persist key patch");
                                }
                            });
                        }
                    }
                    ErrorAction::RateLimited => {
                        // Fail over to the next key/provider without putting the key on cooldown.
                        // Retry short-lived 429s across rounds unless upstream requested a long Retry-After.
                        rate_limit_headers = failure.headers;
                        let retry_after = rate_limit_headers.as_ref().and_then(upstream_retry_after);
                        if fail_status != 403 {
                            match retry_after {
                                None => {
                                    next_round_retryable[provider_idx] = true;
                                }
                                Some(secs) if secs <= PENDING_QUEUE_MAX_DELAY_SECS as i64 => {
                                    next_round_retryable[provider_idx] = true;
                                    round_min_delay = round_min_delay.max(Duration::from_secs(secs.max(0) as u64));
                                }
                                Some(_) => {}
                            }
                        }
                    }
                    ErrorAction::UpstreamError => {
                        if let Some(cp) = circuit_permit.take() {
                            cp.record_upstream_failure(provider.cb_failure_threshold.max(0) as u32, provider.cb_cooldown_s, &reason, now_ms());
                        }
                        if let Some(secs) = failure.headers.as_ref().and_then(upstream_retry_after) {
                            if secs <= PENDING_QUEUE_MAX_DELAY_SECS as i64 {
                                round_min_delay = round_min_delay.max(Duration::from_secs(secs.max(0) as u64));
                            }
                        }
                        next_round_retryable[provider_idx] = true;
                        if attempts.len() < max_attempts
                            && has_more_providers
                            && !apply_jittered_backoff(attempts.len(), base_backoff_ms, Duration::ZERO, overall_deadline).await
                        {
                            break 'rounds;
                        }
                        processing_mark = Instant::now();
                        continue 'providers; // try next provider in this round before retrying this one
                    }
                }
                if attempts.len() < max_attempts
                    && (has_more_keys || has_more_providers)
                    && !apply_jittered_backoff(attempts.len(), base_backoff_ms, Duration::ZERO, overall_deadline).await
                {
                    break 'rounds;
                }
                processing_mark = Instant::now();
            }
        }
        // A follow-up can race the previous stream's disconnect. Recheck once before any upstream attempt.
        if slots_busy && attempts.is_empty() && !waited_for_slot && Instant::now() + BUSY_SLOT_GRACE < overall_deadline {
            waited_for_slot = true;
            tokio::time::sleep(BUSY_SLOT_GRACE).await;
            processing_mark = Instant::now();
            continue 'rounds;
        }
        if !round_made_attempt || attempts.len() >= max_attempts || Instant::now() >= overall_deadline {
            break 'rounds;
        }
        let now = now_ms();
        let any_candidate_available = candidates.iter().enumerate().any(|(idx, p)| {
            next_round_retryable[idx]
                && !matches!(prepared[idx], Some(None))
                && state.runtime.provider_circuit(p.id).can_attempt_now(now)
                && config
                    .keys_by_provider
                    .get(&p.id)
                    .is_some_and(|keys| keys.iter().any(|k| response_affinity.is_none_or(|affinity| affinity.key_id == k.id) && state.runtime.key_runtime(k).is_usable(now)))
        });
        if !any_candidate_available {
            break 'rounds;
        }
        if !apply_jittered_backoff(attempts.len(), base_backoff_ms, round_min_delay, overall_deadline).await {
            break 'rounds;
        }
        processing_mark = Instant::now();
        provider_retryable = next_round_retryable;
        round += 1;
    }
    // All candidate providers/keys failed or were unavailable.
    let summary = if attempts.is_empty() {
        if slots_busy {
            "all usable upstream keys are at their concurrency limit".to_string()
        } else if circuit_skipped == candidate_count {
            "all providers temporarily isolated by circuit breaker".to_string()
        } else {
            "no usable keys (all exhausted, invalid, or disabled)".to_string()
        }
    } else {
        attempts.iter().map(|a| format!("{}/{}: {}", a.provider, a.key, a.action)).collect::<Vec<_>>().join(", ")
    };
    let actions = || attempts.iter().map(|a| a.action.as_str());
    let (status, err_type) = if retry_budget_exhausted {
        (503, "retry_budget_exhausted")
    } else if attempts.is_empty() && slots_busy {
        (429, "rate_limit_error")
    } else if attempts.is_empty() && circuit_skipped > 0 {
        (503, "circuit_open")
    } else if actions().all(|a| matches!(a, "EXHAUSTED" | "INVALID_KEY")) {
        (402, "billing_error")
    } else if actions().all(|a| matches!(a, "RATE_LIMITED" | "EXHAUSTED" | "INVALID_KEY")) {
        (429, "rate_limit_error")
    } else {
        (502, "api_error")
    };
    let last_msg = attempts.last().and_then(|a| a.reason.as_ref()).map(|reason| format!(" Last error: {reason}")).unwrap_or_default();
    let msg =
        format!("[gateway] All providers on route \"{}\" failed ({}).{}", route.map(|route| route.name.as_str()).unwrap_or("gateway key model mapping"), summary, last_msg);
    log.status = status;
    log.latency_ms = started_instant.elapsed().as_millis() as i64;
    log.gateway_overhead_ms = gateway_overhead_ms;
    log.failovers = attempts.len().saturating_sub(1) as i64;
    log.attempts = attempts;
    log.error = Some(msg.clone());
    let attempt_count = log.attempts.len().to_string();
    state.enqueue_log(log);
    let mut headers = vec![("x-gateway-attempts", attempt_count), ("x-request-id", request_id)];
    if status == 429 {
        if let Some(seconds) = rate_limit_headers.as_ref().and_then(upstream_retry_after) {
            headers.push(("retry-after", seconds.to_string()));
        }
    }
    error_response(format, status, &msg, err_type, &headers)
}
fn is_pending_queue_rejection(status: u16, reason: &str) -> bool {
    status == 429 && reason.get(..PENDING_QUEUE_MESSAGE.len()).is_some_and(|prefix| prefix.eq_ignore_ascii_case(PENDING_QUEUE_MESSAGE))
}
fn pending_queue_retry_delay(queue_retries: u32, base_backoff_ms: u64, jitter_ms: u64, retry_after_s: Option<i64>, keep_retrying: bool) -> Option<Duration> {
    if !keep_retrying && queue_retries >= PENDING_QUEUE_RETRIES {
        return None;
    }
    let shift = queue_retries.min(3);
    let backoff_ms = base_backoff_ms.clamp(500, 1_000).saturating_mul(1u64 << shift).min(PENDING_QUEUE_MAX_BACKOFF_MS);
    let delay = Duration::from_millis(backoff_ms.saturating_add(jitter_ms)).max(Duration::from_secs(retry_after_s.unwrap_or(0).max(0) as u64));
    if !keep_retrying && delay > Duration::from_secs(PENDING_QUEUE_MAX_DELAY_SECS) {
        return None;
    }
    Some(delay)
}
fn upstream_retry_after(headers: &HeaderMap) -> Option<i64> {
    let value = headers.get("retry-after")?.to_str().ok()?;
    parse_retry_after(Some(value), chrono::Utc::now().timestamp())
}
async fn apply_jittered_backoff(attempt_num: usize, base_ms: u64, min_delay: Duration, deadline: Instant) -> bool {
    let shift = attempt_num.saturating_sub(1).min(4) as u32;
    let cap = (base_ms.saturating_mul(1u64 << shift)).min(2_000);
    let low = cap / 2;
    let sleep_ms = rand::thread_rng().gen_range(low..=cap);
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
enum Reply<S> {
    Stream { head: Bytes, rest: Option<S> },
    Buffered { bytes: Bytes, metadata: Option<ResponseMetadata>, object: Option<Value> },
}
/// Return only responses that can be committed. Preserve the HTTP status of the
/// attempt even when a read error or an embedded error needs another classification.
async fn send_attempt(
    request: reqwest::RequestBuilder, timeout: Duration, started: Instant, attempt: &mut Attempt, config: &ConfigSnapshot, synthesize: bool,
) -> Result<(HeaderMap, i64, Reply<impl futures_util::Stream<Item = reqwest::Result<Bytes>>>), Box<FailureInfo>> {
    let mut headers = None;
    let result = async {
        let response = tokio::time::timeout(timeout, request.send())
            .await
            .map_err(|_| (0, format!("timeout after {} ms", timeout.as_millis())))?
            .map_err(|err| (0, format!("network error: {err}")))?;
        attempt.status = response.status().as_u16();
        let upstream = headers.insert(response.headers().clone());
        if !response.status().is_success() {
            return Err((attempt.status, response.text().await.unwrap_or_default()));
        }
        if upstream.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.to_ascii_lowercase().contains("text/event-stream")) {
            let peek_timeout = timeout.saturating_sub(started.elapsed()).max(Duration::from_secs(2));
            return match peek_sse_stream(response.bytes_stream(), peek_timeout).await {
                Err(error) => Err((0, error)),
                Ok(PeekOutcome::Error { head_text }) => Err((200, head_text)),
                Ok(PeekOutcome::Content { head, rest }) => Ok((started.elapsed().as_millis() as i64, Reply::Stream { head, rest })),
            };
        }
        let ttfb = started.elapsed().as_millis() as i64;
        let bytes = response.bytes().await.map_err(|err| (0, format!("upstream read error: {err}")))?;
        // Only synthetic SSE needs a full object. Otherwise skip the potentially large content fields.
        let (metadata, object) = if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
            (None, None)
        } else if synthesize {
            let object = serde_json::from_slice::<Value>(&bytes).ok();
            (object.as_ref().and_then(|v| serde::Deserialize::deserialize(v).ok()), object)
        } else {
            (serde_json::from_slice::<ResponseMetadata>(&bytes).ok(), None)
        };
        if metadata.as_ref().is_some_and(ResponseMetadata::failed) {
            return Err((200, String::from_utf8_lossy(&bytes).into_owned()));
        }
        Ok((ttfb, Reply::Buffered { bytes, metadata, object }))
    }
    .await;
    attempt.ms = started.elapsed().as_millis() as u64;
    match result {
        Ok((ttfb, body)) => Ok((headers.expect("accepted response has headers"), ttfb, body)),
        Err((status, text)) => {
            let retry_after = headers.as_ref().and_then(|h| h.get(header::RETRY_AFTER)).and_then(|v| v.to_str().ok());
            let cls = classify(&config.rules, attempt.provider_id, status, &text, retry_after);
            Err(Box::new(FailureInfo { status, text, headers, cls }))
        }
    }
}
fn record_usage(log: &mut RequestLogEntry, config: &ConfigSnapshot, format: WireFormat, usage: TokenUsage, final_usage: bool) {
    log.input_tokens = usage.input;
    log.output_tokens = usage.output;
    log.cache_tokens = usage.cache;
    log.cache_write_tokens = usage.cache_write;
    // Partial SSE counts are useful for diagnostics but cannot be used for billing.
    let billable = if final_usage { usage } else { TokenUsage::default() };
    let resolution = resolve_price(&config.prices, log.upstream_model.as_deref());
    let price = price_usage(&config.prices, &resolution, format.as_str(), &billable);
    log.cost_nano_usd = price.cost_nano_usd;
    log.cost_reason = price.cost_reason;
    log.priced_model = price.priced_model;
    log.price_match_type = Some(price.price_match_type.as_str().to_string());
    log.price_tier_threshold_tokens = price.price_tier_threshold_tokens;
    log.cache_read_savings_nano_usd = price.cache_read_savings_nano_usd;
}

#[allow(clippy::too_many_arguments)]
fn stream_response_to_client<S>(
    provider: &Provider, head: Bytes, mut rest: Option<S>, mut log: RequestLogEntry, started: Instant, config: Arc<ConfigSnapshot>, target_format: WireFormat,
    runtime: Arc<RuntimeState>, gateway_key_id: i64, provider_id: i64, key_id: i64, slots: (KeyPermit, Option<GatewayConcurrencyGuard>), spend_guard: UnknownSpendGuard,
) -> Body
where
    S: futures_util::Stream<Item = reqwest::Result<Bytes>> + Send + Unpin + 'static,
{
    let idle_timeout = Duration::from_millis(provider.stream_idle_timeout_ms.max(config.settings.stream_idle_timeout_ms).clamp(5_000, 600_000) as u64);
    let mut tap = provider.parse_usage.then(|| UsageTap::new(target_format));
    let mut response_context_tap = (target_format == WireFormat::OpenAiResponses).then(ResponseContextTap::default);
    // A bounded channel applies backpressure. Closing the response body cancels the upstream read without waiting for another chunk or an idle timeout.
    let (tx, rx) = mpsc::channel(16);
    tokio::spawn(async move {
        let mut first = (!head.is_empty()).then_some(head);
        log.error = loop {
            let chunk = if let Some(bytes) = first.take() {
                bytes
            } else if let Some(stream) = rest.as_mut() {
                let next = tokio::select! {
                    _ = tx.closed() => break Some("client disconnected".into()),
                    next = tokio::time::timeout(idle_timeout, stream.next()) => next,
                };
                let error = match next {
                    Ok(None) => break None,
                    Ok(Some(Ok(bytes))) => Ok(bytes),
                    Ok(Some(Err(e))) => Err(std::io::Error::other(format!("stream interrupted: {e}"))),
                    Err(_) => Err(std::io::Error::new(std::io::ErrorKind::TimedOut, format!("stream idle timeout after {} ms", idle_timeout.as_millis()))),
                };
                match error {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        let msg = error.to_string();
                        let _ = tx.send(Err(error)).await;
                        break Some(msg);
                    }
                }
            } else {
                break None;
            };
            if let Some(response_context_tap) = &mut response_context_tap {
                for context_id in response_context_tap.feed_sse_bytes(&chunk) {
                    runtime.remember_response_key(gateway_key_id, &context_id, provider_id, key_id, now_ms());
                }
            }
            if let Some(tap) = &mut tap {
                tap.feed_sse_bytes(&chunk);
            }
            if tx.send(Ok(chunk)).await.is_err() {
                break Some("client disconnected".into());
            }
        };
        drop(rest);
        if let Some(response_context_tap) = &mut response_context_tap {
            for context_id in response_context_tap.finish() {
                runtime.remember_response_key(gateway_key_id, &context_id, provider_id, key_id, now_ms());
            }
        }
        if let Some(mut tap) = tap {
            tap.finish_sse();
            record_usage(&mut log, &config, target_format, tap.usage, tap.has_final_usage);
        }
        log.latency_ms = started.elapsed().as_millis() as i64;
        // Keep the sender open until the decision is published, but release both concurrency slots.
        drop(slots);
        spend_guard.complete(log).await;
    });
    Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(rx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::crypto::sha256_hex;
    use crate::db::{init_pool, ConfigSnapshot};
    use tempfile::TempDir;
    #[test]
    fn responses_affinity_hashes_encrypted_content_data_in_any_field_order() {
        let expected = format!("encrypted_sha256:{}", sha256_hex("opaque-context"));
        for body in [r#"{"input":[{"type":"encrypted_content","data":"opaque-context"}]}"#, r#"{"input":[{"data":"opaque-context","type":"encrypted_content"}]}"#] {
            let request: ResponsesAffinityRequest = serde_json::from_str(body).unwrap();
            let ids = request.context_ids();
            assert_eq!(ids.len(), 1);
            assert_eq!(ids[0], expected);
        }
    }
    #[test]
    fn responses_affinity_ignores_empty_and_null_encrypted_context() {
        let request: ResponsesAffinityRequest =
            serde_json::from_str(r#"{"input":[{"type":"reasoning","id":"plain-id","encrypted_content":null},{"type":"encrypted_content","data":""}]}"#).unwrap();
        assert!(request.context_ids().is_empty());
    }
    #[test]
    fn buffered_response_affinity_ignores_its_previous_response_id() {
        let response: ResponsesAffinityResponse = serde_json::from_str(
            r#"{"id":"resp-new","previous_response_id":"resp-old","output":[{"id":"item-1","type":"agent_message","encrypted_content":"opaque-context"}]}"#,
        )
        .unwrap();
        let ids = response.context_ids();
        assert!(ids.contains(&"item_id:item-1".to_string()));
        assert!(!ids.contains(&"response_id:resp-old".to_string()));
    }
    #[test]
    fn pending_queue_rejection_matches_only_429_prefix() {
        assert!(is_pending_queue_rejection(429, "Too many pending requests, please retry later"));
        assert!(is_pending_queue_rejection(429, "too many pending requests"));
        assert!(!is_pending_queue_rejection(429, "Requests per minute exceeded"));
        assert!(!is_pending_queue_rejection(500, "Too many pending requests, please retry later"));
    }
    #[test]
    fn pending_queue_retry_delay_respects_mode_and_caps_backoff() {
        for (retries, retry_after, keep_retrying, expected_ms) in [
            (0, None, false, Some(550)),
            (1, None, false, Some(1_050)),
            (2, None, false, None),
            (0, Some(1), false, Some(1_000)),
            (0, Some(120), false, None),
            (2, None, true, Some(2_050)),
            (50, None, true, Some(2_050)),
            (5, Some(10), true, Some(10_000)),
        ] {
            assert_eq!(pending_queue_retry_delay(retries, 200, 50, retry_after, keep_retrying), expected_ms.map(Duration::from_millis),);
        }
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
            spend_limit_nano_usd: Some(1_000_000),
            enabled: true,
            ..Default::default()
        };
        let uncapped = GatewayKey { id: 8, name: "pending-uncapped".to_string(), key_hash: sha256_hex(uncapped_token), spend_limit_nano_usd: None, ..capped.clone() };
        let config = ConfigSnapshot { version: 1, gateway_keys: [capped, uncapped].into_iter().collect(), ..Default::default() };
        let runtime = RuntimeState::new(config.clone());
        let authenticate = |token| {
            let mut headers = HeaderMap::new();
            headers.insert("x-api-key", HeaderValue::from_static(token));
            authenticate_gateway_key(&headers, &config, &runtime, WireFormat::OpenAiChat)
        };
        assert!(authenticate(capped_token).is_ok());
        runtime.pending_unknown_costs.insert(7, "cancelled".into());
        runtime.pending_unknown_costs.insert(8, "cancelled".into());
        let response = authenticate(capped_token).unwrap_err();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert!(authenticate(uncapped_token).is_ok());
    }
    #[tokio::test]
    async fn detached_request_accounting_survives_waiting_on_state_lock() {
        let dir = TempDir::new().unwrap();
        let cfg = AppConfig::for_test(dir.path().join("accounting-test.db"), "test-encryption-key-material-32bytes!", "unused-test-password-hash");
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
            format: "openai-chat".to_string(),
            path: "/v1/chat/completions".to_string(),
            model: Some("gpt-4o".to_string()),
            upstream_model: Some("gpt-4o".to_string()),
            status: 200,
            latency_ms: 10,
            upstream_ttfb_ms: Some(5),
            ttfb_ms: Some(5),
            input_tokens: Some(1),
            output_tokens: Some(1),
            cost_nano_usd: Some(100),
            priced_model: Some("gpt-4o".to_string()),
            price_match_type: Some("exact".to_string()),
            ..Default::default()
        };
        let spend_guard = UnknownSpendGuard::new(&state, key_id, &entry.request_id);
        drop(tokio::spawn(spend_guard.complete(entry)));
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
