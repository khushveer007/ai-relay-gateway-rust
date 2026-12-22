use crate::crypto::{decrypt_secret, redact_secret};
use crate::db::models::{BalanceMode, ErrorAction, ErrorRule, Provider, ProviderKey, WireFormat};
use crate::domain::error_rules::{classify, Classification};
use crate::proxy::formats::{build_upstream_url, looks_like_json_error};
use crate::proxy::sse::{peek_sse_stream, PeekOutcome};
use crate::security::{validate_upstream_url, SafeDnsResolver};
use anyhow::{anyhow, bail, Result};
use chrono::{Duration as ChronoDuration, Utc};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use url::Url;
pub const NOT_A_MODEL_LIST: &str = "The relay answered 200 but did not return a model list";
const NO_TEXT_FORMAT: &str = "Key test requires a supported text format. Image endpoints are not used for key tests.";
const MANAGEMENT_TIMEOUT: Duration = Duration::from_secs(15);
fields! { #[derive(Debug, Clone, Default, Serialize)] BalanceResult {
    supported: bool, balance: Option<f64>, #[serde(skip_serializing_if = "Option::is_none")] error: Option<String>,
}}
fields! { #[derive(Debug, Clone, Serialize)] TestKeyResult {
    ok: bool, status: u16, ms: u64, #[serde(skip_serializing_if = "Option::is_none")] cls: Option<Classification>, message: String,
}}
impl TestKeyResult {
    fn failure(ms: u64, message: impl ToString) -> Self {
        Self { ok: false, status: 0, ms, cls: None, message: message.to_string() }
    }
}
fields! { #[derive(Debug, Clone, Serialize)] HealthProbeResult { healthy: bool, status: u16, ms: u64, detail: String, }}
#[derive(Clone)]
pub struct UpstreamClient {
    http: reqwest::Client,
    allow_private: bool,
}
impl UpstreamClient {
    pub fn new(allow_private: bool) -> Result<Self> {
        let http = reqwest::Client::builder()
            .use_rustls_tls()
            .dns_resolver(SafeDnsResolver::new(allow_private))
            .pool_idle_timeout(Duration::from_secs(90))
            .pool_max_idle_per_host(32)
            .tcp_keepalive(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self { http, allow_private })
    }
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }
    pub fn allow_private(&self) -> bool {
        self.allow_private
    }
    fn auth_headers(api_key: &str, extra: &BTreeMap<String, String>, probe: Option<WireFormat>, stream: bool) -> Result<HeaderMap> {
        let mut h = HeaderMap::new();
        h.insert(AUTHORIZATION, HeaderValue::from_str(&format!("Bearer {api_key}"))?);
        // Management GETs carry both forms of authentication.
        if matches!(probe, None | Some(WireFormat::Anthropic)) {
            h.insert("x-api-key", HeaderValue::from_str(api_key)?);
            h.insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
        }
        let accept = if stream { "text/event-stream, application/json" } else { "application/json" };
        h.insert(ACCEPT, HeaderValue::from_static(accept));
        if probe.is_some() {
            h.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        }
        for (k, v) in extra {
            if let (Ok(name), Ok(val)) = (HeaderName::from_bytes(k.trim().as_bytes()), HeaderValue::from_str(v.trim())) {
                h.insert(name, val);
            }
        }
        Ok(h)
    }
    async fn get_json(&self, url: &str, api_key: &str, extra: &BTreeMap<String, String>) -> Result<Value> {
        validate_upstream_url(url, self.allow_private)?;
        let headers = Self::auth_headers(api_key, extra, None, false)?;
        let res = self.http.get(url).headers(headers).timeout(MANAGEMENT_TIMEOUT).send().await.map_err(|e| anyhow!("network error: {e}"))?;
        let status = res.status().as_u16();
        let raw_text = res.text().await.unwrap_or_default();
        let text = redact_secret(&raw_text, api_key);
        if !(200..300).contains(&status) {
            let preview: String = text.chars().take(200).collect();
            bail!("HTTP {status}: {preview}");
        }
        serde_json::from_str(&text).map_err(|_| {
            let preview: String = text.chars().take(120).collect();
            anyhow!("not JSON: {preview}")
        })
    }
    pub async fn fetch_models(&self, base_url: &str, extra_headers: &BTreeMap<String, String>, api_key: &str, strict: bool) -> Result<Vec<String>> {
        let url = build_upstream_url(base_url, "/v1/models", "?limit=1000");
        let val = self.get_json(&url, api_key, extra_headers).await?;
        let arr = val.as_array().or_else(|| val.get("data")?.as_array()).or_else(|| val.get("models")?.as_array());
        let Some(items) = arr else {
            if strict {
                bail!("HTTP 200: {NOT_A_MODEL_LIST}");
            }
            return Ok(Vec::new());
        };
        let mut ids: Vec<String> = items
            .iter()
            .filter_map(|item| item.as_str().or_else(|| item.get("id")?.as_str()).or_else(|| item.get("name")?.as_str()))
            .map(|m| m.strip_prefix("models/").unwrap_or(m).to_string())
            .filter(|s| !s.is_empty())
            .collect();
        ids.sort();
        ids.dedup();
        Ok(ids)
    }
    pub async fn check_balance(&self, provider: &Provider, key: &ProviderKey, encryption_key: &str) -> BalanceResult {
        if provider.balance_mode == BalanceMode::None {
            return BalanceResult::default();
        }
        self.fetch_balance(provider, key, encryption_key).await.unwrap_or_else(|err| BalanceResult { error: Some(err.to_string()), ..Default::default() })
    }
    async fn fetch_balance(&self, provider: &Provider, key: &ProviderKey, encryption_key: &str) -> Result<BalanceResult> {
        let api_key = decrypt_secret(&key.key_enc, encryption_key)?;
        let headers = &provider.extra_headers;
        let base = &provider.base_url;
        let balance = if provider.balance_mode == BalanceMode::Custom {
            let (Some(path), Some(field)) = (&provider.balance_path, &provider.balance_field) else {
                bail!("custom balance path/field not configured");
            };
            let url = resolve_balance_url(base, path)?;
            let val = self.get_json(&url, &api_key, headers).await?;
            let raw = read_json_path(&val, field).and_then(json_to_f64);
            let Some(n) = raw.filter(|n| n.is_finite()) else {
                // The endpoint was reachable even though this field is not usable.
                return Ok(BalanceResult { supported: true, balance: None, error: Some(format!("field \"{field}\" not numeric")) });
            };
            n / provider.balance_divisor.max(1e-9)
        } else {
            // Standard OpenAI / new-api / one-api billing endpoints.
            let sub_url = build_upstream_url(base, "/v1/dashboard/billing/subscription", "");
            let sub = self.get_json(&sub_url, &api_key, headers).await?;
            let hard = sub
                .get("hard_limit_usd")
                .or_else(|| sub.get("system_hard_limit_usd"))
                .and_then(json_to_f64)
                .filter(|n| n.is_finite())
                .ok_or_else(|| anyhow!("subscription response has no hard_limit_usd"))?;
            let now = Utc::now();
            let start = (now - ChronoDuration::days(99)).format("%Y-%m-%d");
            let end = (now + ChronoDuration::days(1)).format("%Y-%m-%d");
            let usage_url = build_upstream_url(base, "/v1/dashboard/billing/usage", &format!("?start_date={start}&end_date={end}"));
            let usage = self.get_json(&usage_url, &api_key, headers).await?;
            let used = usage.get("total_usage").and_then(json_to_f64).unwrap_or(0.0) / 100.0;
            ((hard - used) * 10_000.0).round() / 10_000.0
        };
        Ok(BalanceResult { supported: true, balance: Some(balance), error: None })
    }
    async fn send_test_probe(&self, provider: &Provider, rules: &[ErrorRule], api_key: &str, format: WireFormat, model: &str, stream: bool) -> TestKeyResult {
        let (path, payload) = match format {
            WireFormat::OpenAiChat | WireFormat::Anthropic => {
                let path = if format == WireFormat::Anthropic { "/v1/messages" } else { "/v1/chat/completions" };
                (path, json!({"model": model, "max_tokens": 1, "messages": [{"role": "user", "content": "hi"}]}))
            }
            WireFormat::OpenAiResponses => {
                let mut body = json!({"model": model, "max_output_tokens": 16, "input": "hi"});
                if stream {
                    body["stream"] = Value::Bool(true);
                }
                ("/v1/responses", body)
            }
            WireFormat::OpenAiImageGeneration | WireFormat::OpenAiImageEdit => return TestKeyResult::failure(0, NO_TEXT_FORMAT),
        };
        let url = build_upstream_url(&provider.base_url, path, "");
        if let Err(e) = validate_upstream_url(&url, self.allow_private) {
            return TestKeyResult::failure(0, e);
        }
        let t0 = Instant::now();
        let elapsed = || t0.elapsed().as_millis() as u64;
        let headers = match Self::auth_headers(api_key, &provider.extra_headers, Some(format), stream) {
            Ok(h) => h,
            Err(e) => return TestKeyResult::failure(0, e),
        };
        let timeout = Duration::from_millis((provider.timeout_ms as u64).clamp(1_000, 30_000));
        let res = match self.http.post(&url).headers(headers).json(&payload).timeout(timeout).send().await {
            Ok(res) => res,
            Err(e) => return TestKeyResult::failure(elapsed(), format!("network error: {e}")),
        };
        let status = res.status().as_u16();
        let success = res.status().is_success();
        let sse = success && res.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.to_ascii_lowercase().contains("text/event-stream"));
        let retry_after = res.headers().get("retry-after").and_then(|v| v.to_str().ok()).map(str::to_owned);
        let ok = |ms| TestKeyResult { ok: true, status, ms, cls: None, message: format!("OK ({model} via {path})") };
        let classify_error = |text: &str| {
            let effective = if success { 200 } else { status };
            classify(rules, provider.id, effective, text, retry_after.as_deref())
        };
        let (cls, ms) = if sse {
            let peek_timeout = timeout.saturating_sub(t0.elapsed()).max(Duration::from_secs(2));
            match peek_sse_stream(res.bytes_stream(), peek_timeout).await {
                Ok(PeekOutcome::Content { .. }) => return ok(elapsed()),
                Ok(PeekOutcome::Error { head_text }) => {
                    let cls = classify_error(&redact_secret(&head_text, api_key));
                    (cls, elapsed())
                }
                Err(msg) => return TestKeyResult::failure(elapsed(), redact_secret(&msg, api_key)),
            }
        } else {
            let text = redact_secret(&res.text().await.unwrap_or_default(), api_key);
            let ms = elapsed();
            if success && !looks_like_json_error(&text) {
                return ok(ms);
            }
            (classify_error(&text), ms)
        };
        TestKeyResult { ok: false, status, ms, message: format!("HTTP {status}: {}", cls.reason), cls: Some(cls) }
    }
    /// Sends a minimal 1-token request to verify key validity and quota.
    /// Falls back across enabled text wire formats if an endpoint is disabled or unsupported.
    pub async fn test_key(&self, provider: &Provider, key: &ProviderKey, rules: &[ErrorRule], encryption_key: &str) -> TestKeyResult {
        let model = provider.test_model.as_ref().or_else(|| provider.models.first()).or_else(|| provider.model_map.values().next());
        let Some(model) = model else { return TestKeyResult::failure(0, "No test model: set one in the provider or fetch the model list.") };
        let api_key = match decrypt_secret(&key.key_enc, encryption_key) {
            Ok(k) => k,
            Err(e) => return TestKeyResult::failure(0, e),
        };
        let mut first_failure: Option<TestKeyResult> = None;
        for format in test_key_formats(provider) {
            let mut result = self.send_test_probe(provider, rules, &api_key, format, model, false).await;
            if !result.ok
                && provider.supports_streaming
                && format == WireFormat::OpenAiResponses
                && result.status == 400
                && result.message.to_ascii_lowercase().contains("stream")
            {
                result = self.send_test_probe(provider, rules, &api_key, format, model, true).await;
            }
            if !should_try_next_test_format(&result) {
                return result;
            }
            first_failure.get_or_insert(result);
        }
        first_failure.unwrap_or_else(|| TestKeyResult::failure(0, NO_TEXT_FORMAT))
    }
    /// Lightweight provider health check via `GET /v1/models` with an active key.
    pub async fn health_probe(&self, provider: &Provider, api_key: &str) -> HealthProbeResult {
        let t0 = Instant::now();
        match self.fetch_models(&provider.base_url, &provider.extra_headers, api_key, true).await {
            Ok(models) => HealthProbeResult { healthy: true, status: 200, ms: t0.elapsed().as_millis() as u64, detail: format!("OK ({} models)", models.len()) },
            Err(e) => {
                let msg = redact_secret(&e.to_string(), api_key);
                HealthProbeResult { healthy: false, status: 0, ms: t0.elapsed().as_millis() as u64, detail: msg.chars().take(240).collect() }
            }
        }
    }
}

pub fn resolve_balance_url(base_url: &str, path: &str) -> Result<String> {
    let trimmed = path.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return Ok(trimmed.to_string());
    }
    if trimmed.starts_with("/v1/") {
        return Ok(build_upstream_url(base_url, trimmed, ""));
    }
    let parsed = Url::parse(base_url)?;
    let joined = parsed.join(trimmed)?;
    Ok(joined.to_string())
}
pub fn read_json_path<'a>(val: &'a Value, path: &str) -> Option<&'a Value> {
    let mut cur = val;
    for part in path.split('.').filter(|p| !p.is_empty()) {
        if let Some(arr) = cur.as_array() {
            let idx: usize = part.parse().ok()?;
            cur = arr.get(idx)?;
        } else {
            cur = cur.get(part)?;
        }
    }
    Some(cur)
}
fn test_key_formats(provider: &Provider) -> Vec<WireFormat> {
    use WireFormat::{Anthropic, OpenAiChat, OpenAiResponses};
    let preferred = match provider.provider_type.as_str() {
        "openai-responses" => [OpenAiResponses, OpenAiChat, Anthropic],
        "anthropic" => [Anthropic, OpenAiChat, OpenAiResponses],
        _ => [OpenAiChat, OpenAiResponses, Anthropic],
    };
    preferred.into_iter().filter(|f| provider.formats.contains(f)).collect()
}
fn should_try_next_test_format(result: &TestKeyResult) -> bool {
    !result.ok
        && matches!(result.status, 400 | 403 | 404 | 405 | 422 | 501)
        && !matches!(result.cls.as_ref().map(|c| c.action), Some(ErrorAction::InvalidKey | ErrorAction::Exhausted))
}
fn json_to_f64(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())
}
