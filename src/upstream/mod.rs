use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use chrono::{Duration as ChronoDuration, Utc};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use serde::Serialize;
use serde_json::Value;
use url::Url;

use crate::crypto::{decrypt_secret, redact_secret};
use crate::db::models::{BalanceMode, ErrorAction, ErrorRule, Provider, ProviderKey, WireFormat};
use crate::domain::error_rules::{classify, Classification};
use crate::proxy::formats::{build_upstream_url, looks_like_json_error};
use crate::proxy::sse::{peek_sse_stream, PeekOutcome};
use crate::security::{validate_upstream_url, SafeDnsResolver};

pub const NOT_A_MODEL_LIST: &str = "The relay answered 200 but did not return a model list";
const MANAGEMENT_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Serialize)]
pub struct BalanceResult {
    pub supported: bool,
    pub balance: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TestKeyResult {
    pub ok: bool,
    pub status: u16,
    pub ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cls: Option<Classification>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct HealthProbeResult {
    pub healthy: bool,
    pub status: u16,
    pub ms: u64,
    pub detail: String,
}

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
        Ok(Self {
            http,
            allow_private,
        })
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    pub fn allow_private(&self) -> bool {
        self.allow_private
    }

    fn auth_headers(api_key: &str, extra: &BTreeMap<String, String>) -> Result<HeaderMap> {
        let mut h = HeaderMap::new();
        h.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {api_key}"))?,
        );
        h.insert(
            HeaderName::from_static("x-api-key"),
            HeaderValue::from_str(api_key)?,
        );
        h.insert(
            HeaderName::from_static("anthropic-version"),
            HeaderValue::from_static("2023-06-01"),
        );
        h.insert(ACCEPT, HeaderValue::from_static("application/json"));
        for (k, v) in extra {
            if let (Ok(name), Ok(val)) = (
                HeaderName::from_bytes(k.trim().as_bytes()),
                HeaderValue::from_str(v.trim()),
            ) {
                h.insert(name, val);
            }
        }
        Ok(h)
    }

    async fn get_json(
        &self,
        url: &str,
        api_key: &str,
        extra: &BTreeMap<String, String>,
    ) -> Result<Value> {
        validate_upstream_url(url, self.allow_private)?;
        let headers = Self::auth_headers(api_key, extra)?;
        let res = self
            .http
            .get(url)
            .headers(headers)
            .timeout(MANAGEMENT_TIMEOUT)
            .send()
            .await
            .map_err(|e| anyhow!("network error: {e}"))?;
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

    pub async fn fetch_models(
        &self,
        base_url: &str,
        extra_headers: &BTreeMap<String, String>,
        api_key: &str,
        strict: bool,
    ) -> Result<Vec<String>> {
        let url = build_upstream_url(base_url, "/v1/models", "?limit=1000");
        let val = self.get_json(&url, api_key, extra_headers).await?;
        let arr = if let Some(a) = val.as_array() {
            Some(a)
        } else if let Some(a) = val.get("data").and_then(|v| v.as_array()) {
            Some(a)
        } else {
            val.get("models").and_then(|v| v.as_array())
        };
        let Some(items) = arr else {
            if strict {
                bail!("HTTP 200: {NOT_A_MODEL_LIST}");
            }
            return Ok(Vec::new());
        };
        let mut ids: Vec<String> = items
            .iter()
            .filter_map(|item| {
                let s = if let Some(s) = item.as_str() {
                    Some(s)
                } else {
                    item.get("id")
                        .and_then(|v| v.as_str())
                        .or_else(|| item.get("name").and_then(|v| v.as_str()))
                };
                s.map(|m| m.strip_prefix("models/").unwrap_or(m).to_string())
            })
            .filter(|s| !s.is_empty())
            .collect();
        ids.sort();
        ids.dedup();
        Ok(ids)
    }

    pub async fn check_balance(
        &self,
        provider: &Provider,
        key: &ProviderKey,
        encryption_key: &str,
    ) -> BalanceResult {
        if provider.balance_mode == BalanceMode::None {
            return BalanceResult {
                supported: false,
                balance: None,
                error: None,
            };
        }
        let api_key = match decrypt_secret(&key.key_enc, encryption_key) {
            Ok(k) => k,
            Err(e) => {
                return BalanceResult {
                    supported: false,
                    balance: None,
                    error: Some(e.to_string()),
                };
            }
        };

        if provider.balance_mode == BalanceMode::Custom {
            let (Some(path), Some(field)) = (&provider.balance_path, &provider.balance_field)
            else {
                return BalanceResult {
                    supported: false,
                    balance: None,
                    error: Some("custom balance path/field not configured".to_string()),
                };
            };
            let url = match resolve_balance_url(&provider.base_url, path) {
                Ok(u) => u,
                Err(e) => {
                    return BalanceResult {
                        supported: false,
                        balance: None,
                        error: Some(e.to_string()),
                    };
                }
            };
            match self
                .get_json(&url, api_key.as_str(), &provider.extra_headers)
                .await
            {
                Ok(val) => {
                    let raw = read_json_path(&val, field).and_then(json_to_f64);
                    match raw {
                        Some(n) if n.is_finite() => BalanceResult {
                            supported: true,
                            balance: Some(n / provider.balance_divisor.max(1e-9)),
                            error: None,
                        },
                        _ => BalanceResult {
                            supported: true,
                            balance: None,
                            error: Some(format!("field \"{field}\" not numeric")),
                        },
                    }
                }
                Err(e) => BalanceResult {
                    supported: false,
                    balance: None,
                    error: Some(e.to_string()),
                },
            }
        } else {
            // Standard OpenAI / new-api / one-api billing endpoints
            let sub_url =
                build_upstream_url(&provider.base_url, "/v1/dashboard/billing/subscription", "");
            let sub = match self
                .get_json(&sub_url, api_key.as_str(), &provider.extra_headers)
                .await
            {
                Ok(v) => v,
                Err(e) => {
                    return BalanceResult {
                        supported: false,
                        balance: None,
                        error: Some(e.to_string()),
                    };
                }
            };
            let hard = sub
                .get("hard_limit_usd")
                .or_else(|| sub.get("system_hard_limit_usd"))
                .and_then(json_to_f64);
            let Some(hard) = hard.filter(|v| v.is_finite()) else {
                return BalanceResult {
                    supported: false,
                    balance: None,
                    error: Some("subscription response has no hard_limit_usd".to_string()),
                };
            };
            let now = Utc::now();
            let start = (now - ChronoDuration::days(99)).format("%Y-%m-%d");
            let end = (now + ChronoDuration::days(1)).format("%Y-%m-%d");
            let usage_url = build_upstream_url(
                &provider.base_url,
                "/v1/dashboard/billing/usage",
                &format!("?start_date={start}&end_date={end}"),
            );
            match self
                .get_json(&usage_url, api_key.as_str(), &provider.extra_headers)
                .await
            {
                Ok(usage) => {
                    let used = usage
                        .get("total_usage")
                        .and_then(json_to_f64)
                        .unwrap_or(0.0)
                        / 100.0;
                    let bal = ((hard - used) * 10_000.0).round() / 10_000.0;
                    BalanceResult {
                        supported: true,
                        balance: Some(bal),
                        error: None,
                    }
                }
                Err(e) => BalanceResult {
                    supported: false,
                    balance: None,
                    error: Some(e.to_string()),
                },
            }
        }
    }

    fn test_auth_headers(
        format: WireFormat,
        api_key: &str,
        extra: &BTreeMap<String, String>,
        stream: bool,
    ) -> Result<HeaderMap> {
        let mut h = HeaderMap::new();
        h.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {api_key}"))?,
        );
        if format == WireFormat::Anthropic {
            h.insert(
                HeaderName::from_static("x-api-key"),
                HeaderValue::from_str(api_key)?,
            );
            h.insert(
                HeaderName::from_static("anthropic-version"),
                HeaderValue::from_static("2023-06-01"),
            );
        }
        h.insert(
            ACCEPT,
            HeaderValue::from_static(if stream {
                "text/event-stream, application/json"
            } else {
                "application/json"
            }),
        );
        h.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        for (k, v) in extra {
            if let (Ok(name), Ok(val)) = (
                HeaderName::from_bytes(k.trim().as_bytes()),
                HeaderValue::from_str(v.trim()),
            ) {
                h.insert(name, val);
            }
        }
        Ok(h)
    }

    async fn send_test_probe(
        &self,
        provider: &Provider,
        rules: &[ErrorRule],
        api_key: &str,
        format: WireFormat,
        model: &str,
        stream: bool,
    ) -> TestKeyResult {
        let (path, payload) = match format {
            WireFormat::OpenAiChat => (
                "/v1/chat/completions",
                serde_json::json!({
                    "model": model,
                    "max_tokens": 1,
                    "messages": [{"role": "user", "content": "hi"}]
                }),
            ),
            WireFormat::Anthropic => (
                "/v1/messages",
                serde_json::json!({
                    "model": model,
                    "max_tokens": 1,
                    "messages": [{"role": "user", "content": "hi"}]
                }),
            ),
            WireFormat::OpenAiResponses => {
                let mut body = serde_json::json!({
                    "model": model,
                    "max_output_tokens": 16,
                    "input": "hi"
                });
                if stream {
                    body["stream"] = serde_json::json!(true);
                }
                ("/v1/responses", body)
            }
            WireFormat::OpenAiImageGeneration | WireFormat::OpenAiImageEdit => {
                return TestKeyResult {
                    ok: false,
                    status: 0,
                    ms: 0,
                    cls: None,
                    message: "Key test requires a supported text format. Image endpoints are not used for key tests.".to_string(),
                };
            }
        };

        let url = build_upstream_url(&provider.base_url, path, "");
        if let Err(e) = validate_upstream_url(&url, self.allow_private) {
            return TestKeyResult {
                ok: false,
                status: 0,
                ms: 0,
                cls: None,
                message: e.to_string(),
            };
        }

        let t0 = Instant::now();
        let headers =
            match Self::test_auth_headers(format, api_key, &provider.extra_headers, stream) {
                Ok(h) => h,
                Err(e) => {
                    return TestKeyResult {
                        ok: false,
                        status: 0,
                        ms: 0,
                        cls: None,
                        message: e.to_string(),
                    };
                }
            };
        let timeout = Duration::from_millis((provider.timeout_ms as u64).clamp(1_000, 30_000));

        match self
            .http
            .post(&url)
            .headers(headers)
            .json(&payload)
            .timeout(timeout)
            .send()
            .await
        {
            Ok(res) => {
                let status = res.status().as_u16();
                let content_type = res
                    .headers()
                    .get(CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let retry_after = res
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);

                if (200..300).contains(&status) && content_type.contains("text/event-stream") {
                    let peek_timeout = timeout
                        .saturating_sub(t0.elapsed())
                        .max(Duration::from_secs(2));
                    match peek_sse_stream(res.bytes_stream(), peek_timeout).await {
                        Ok(PeekOutcome::Content { .. }) => {
                            return TestKeyResult {
                                ok: true,
                                status,
                                ms: t0.elapsed().as_millis() as u64,
                                cls: None,
                                message: format!("OK ({model} via {path})"),
                            };
                        }
                        Ok(PeekOutcome::Error { head_text }) => {
                            let text = redact_secret(&head_text, api_key);
                            let cls =
                                classify(rules, provider.id, 200, &text, retry_after.as_deref());
                            let message = format!("HTTP {status}: {}", cls.reason);
                            return TestKeyResult {
                                ok: false,
                                status,
                                ms: t0.elapsed().as_millis() as u64,
                                cls: Some(cls),
                                message,
                            };
                        }
                        Err(err_msg) => {
                            return TestKeyResult {
                                ok: false,
                                status: 0,
                                ms: t0.elapsed().as_millis() as u64,
                                cls: None,
                                message: redact_secret(&err_msg, api_key),
                            };
                        }
                    }
                }

                let text = redact_secret(&res.text().await.unwrap_or_default(), api_key);
                let ms = t0.elapsed().as_millis() as u64;
                if (200..300).contains(&status) && !looks_like_json_error(&text) {
                    return TestKeyResult {
                        ok: true,
                        status,
                        ms,
                        cls: None,
                        message: format!("OK ({model} via {path})"),
                    };
                }
                let eff_status = if (200..300).contains(&status) {
                    200
                } else {
                    status
                };
                let cls = classify(
                    rules,
                    provider.id,
                    eff_status,
                    &text,
                    retry_after.as_deref(),
                );
                let message = format!("HTTP {status}: {}", cls.reason);
                TestKeyResult {
                    ok: false,
                    status,
                    ms,
                    cls: Some(cls),
                    message,
                }
            }
            Err(e) => TestKeyResult {
                ok: false,
                status: 0,
                ms: t0.elapsed().as_millis() as u64,
                cls: None,
                message: format!("network error: {e}"),
            },
        }
    }

    /// Sends a minimal 1-token request to verify key validity and quota.
    /// Falls back across enabled text wire formats if an endpoint is disabled or unsupported.
    pub async fn test_key(
        &self,
        provider: &Provider,
        key: &ProviderKey,
        rules: &[ErrorRule],
        encryption_key: &str,
    ) -> TestKeyResult {
        let model = provider
            .test_model
            .clone()
            .or_else(|| provider.models.first().cloned())
            .or_else(|| provider.model_map.values().next().cloned());
        let Some(model) = model else {
            return TestKeyResult {
                ok: false,
                status: 0,
                ms: 0,
                cls: None,
                message: "No test model: set one in the provider or fetch the model list."
                    .to_string(),
            };
        };
        let api_key = match decrypt_secret(&key.key_enc, encryption_key) {
            Ok(k) => k,
            Err(e) => {
                return TestKeyResult {
                    ok: false,
                    status: 0,
                    ms: 0,
                    cls: None,
                    message: e.to_string(),
                };
            }
        };

        let formats = test_key_formats(provider);
        if formats.is_empty() {
            return TestKeyResult {
                ok: false,
                status: 0,
                ms: 0,
                cls: None,
                message: "Key test requires a supported text format. Image endpoints are not used for key tests.".to_string(),
            };
        }

        let mut first_failure: Option<TestKeyResult> = None;
        for format in formats {
            let mut result = self
                .send_test_probe(provider, rules, api_key.as_str(), format, &model, false)
                .await;
            if !result.ok
                && provider.supports_streaming
                && format == WireFormat::OpenAiResponses
                && result.status == 400
                && result.message.to_ascii_lowercase().contains("stream")
            {
                result = self
                    .send_test_probe(provider, rules, api_key.as_str(), format, &model, true)
                    .await;
            }
            if result.ok {
                return result;
            }
            if !should_try_next_test_format(&result) {
                return result;
            }
            if first_failure.is_none() {
                first_failure = Some(result);
            }
        }

        first_failure.unwrap_or_else(|| TestKeyResult {
            ok: false,
            status: 0,
            ms: 0,
            cls: None,
            message: "Key test failed on all enabled text formats.".to_string(),
        })
    }

    /// Lightweight provider health check via `GET /v1/models` with an active key.
    pub async fn health_probe(&self, provider: &Provider, api_key: &str) -> HealthProbeResult {
        let t0 = Instant::now();
        match self
            .fetch_models(&provider.base_url, &provider.extra_headers, api_key, true)
            .await
        {
            Ok(models) => HealthProbeResult {
                healthy: true,
                status: 200,
                ms: t0.elapsed().as_millis() as u64,
                detail: format!("OK ({} models)", models.len()),
            },
            Err(e) => {
                let msg = redact_secret(&e.to_string(), api_key);
                HealthProbeResult {
                    healthy: false,
                    status: 0,
                    ms: t0.elapsed().as_millis() as u64,
                    detail: msg.chars().take(240).collect(),
                }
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
    let preferred: &[WireFormat] = match provider.provider_type.as_str() {
        "openai-responses" => &[
            WireFormat::OpenAiResponses,
            WireFormat::OpenAiChat,
            WireFormat::Anthropic,
        ],
        "anthropic" => &[
            WireFormat::Anthropic,
            WireFormat::OpenAiChat,
            WireFormat::OpenAiResponses,
        ],
        _ => &[
            WireFormat::OpenAiChat,
            WireFormat::OpenAiResponses,
            WireFormat::Anthropic,
        ],
    };
    preferred
        .iter()
        .copied()
        .filter(|f| provider.formats.contains(f))
        .collect()
}

fn should_try_next_test_format(result: &TestKeyResult) -> bool {
    if result.ok || result.status == 0 {
        return false;
    }
    if let Some(ref cls) = result.cls {
        if matches!(cls.action, ErrorAction::InvalidKey | ErrorAction::Exhausted) {
            return false;
        }
    }
    matches!(result.status, 400 | 403 | 404 | 405 | 422 | 501)
}

fn json_to_f64(v: &Value) -> Option<f64> {
    if let Some(n) = v.as_f64() {
        Some(n)
    } else if let Some(s) = v.as_str() {
        s.trim().parse::<f64>().ok()
    } else {
        None
    }
}
