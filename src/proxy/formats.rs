use crate::db::models::WireFormat;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use bytes::{Bytes, BytesMut};
use serde_json::{json, Value};
use std::collections::BTreeMap;
/// Detect client wire format from request path.
pub fn detect_format(path: &str) -> WireFormat {
    if path.starts_with("/v1/messages") {
        WireFormat::Anthropic
    } else if path.starts_with("/v1/responses") {
        WireFormat::OpenAiResponses
    } else if path.starts_with("/v1/images/generations") {
        WireFormat::OpenAiImageGeneration
    } else if path.starts_with("/v1/images/edits") {
        WireFormat::OpenAiImageEdit
    } else {
        WireFormat::OpenAiChat
    }
}

/// Join provider `base_url` with incoming path and optional query string (`?foo=bar`). Accepts base URLs with or without a trailing `/v1`.
pub fn build_upstream_url(base_url: &str, path: &str, search: &str) -> String {
    let mut base = base_url.trim().trim_end_matches('/');
    if base.len() >= 3 && base[base.len() - 3..].eq_ignore_ascii_case("/v1") && path.starts_with("/v1/") {
        base = &base[..base.len() - 3];
    }
    format!("{base}{path}{search}")
}
const DROP_REQUEST_HEADERS: &[&str] = &[
    "host",
    "authorization",
    "x-api-key",
    "api-key",
    "cookie",
    "content-length",
    "accept-encoding",
    "connection",
    "keep-alive",
    "transfer-encoding",
    "upgrade",
    "cdn-loop",
    "true-client-ip",
    "x-real-ip",
    "x-forwarded-for",
    "x-forwarded-proto",
    "x-forwarded-host",
];

fn forwarded_headers(headers: &HeaderMap, drop: &[&str]) -> HeaderMap {
    let mut out = HeaderMap::new();
    for (name, value) in headers {
        // HeaderName is normalized to lowercase by http.
        if !drop.contains(&name.as_str()) && !name.as_str().starts_with("cf-") {
            out.append(name.clone(), value.clone());
        }
    }
    out
}
pub fn build_upstream_headers(incoming: &HeaderMap, target_format: WireFormat, api_key: &str, extra: &BTreeMap<String, String>) -> HeaderMap {
    let mut out = forwarded_headers(incoming, DROP_REQUEST_HEADERS);
    if let Ok(val) = HeaderValue::from_str(&format!("Bearer {api_key}")) {
        out.insert(axum::http::header::AUTHORIZATION, val);
    }
    if target_format == WireFormat::Anthropic {
        if let Ok(val) = HeaderValue::from_str(api_key) {
            out.insert(HeaderName::from_static("x-api-key"), val);
        }
        out.entry("anthropic-version").or_insert(HeaderValue::from_static("2023-06-01"));
    }
    out.entry(axum::http::header::CONTENT_TYPE).or_insert(HeaderValue::from_static("application/json"));
    for (k, v) in extra {
        if let (Ok(name), Ok(val)) = (HeaderName::from_bytes(k.trim().as_bytes()), HeaderValue::from_str(v.trim())) {
            out.insert(name, val);
        }
    }
    out
}
const DROP_RESPONSE_HEADERS: &[&str] = &["content-length", "content-encoding", "transfer-encoding", "connection", "keep-alive", "set-cookie"];
pub fn build_client_headers(upstream: &HeaderMap, extra: &[(&str, String)]) -> HeaderMap {
    let mut out = forwarded_headers(upstream, DROP_RESPONSE_HEADERS);
    for (k, v) in extra {
        let sanitized: String = v.chars().map(|c| if c.is_ascii() && c != '\r' && c != '\n' && c != '\0' { c } else { '?' }).collect();
        if let (Ok(name), Ok(val)) = (HeaderName::from_bytes(k.as_bytes()), HeaderValue::from_str(&sanitized)) {
            out.insert(name, val);
        }
    }
    out
}
/// Extract candidate gateway tokens from `Authorization: Bearer ...`, `x-api-key`, and `api-key`.
/// Candidates starting with `sk-gw-` are prioritized first.
pub fn extract_client_tokens(headers: &HeaderMap) -> Vec<String> {
    let mut candidates = Vec::new();
    let mut push = |raw: &str| {
        let t = raw.trim();
        if !t.is_empty() && t.len() <= 512 && !candidates.iter().any(|x| x == t) {
            candidates.push(t.to_string());
        }
    };
    if let Some(auth) = headers.get(axum::http::header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        let trimmed = auth.trim();
        if trimmed.len() > 7 && trimmed[..7].eq_ignore_ascii_case("bearer ") {
            push(&trimmed[7..]);
        }
    }
    for key in ["x-api-key", "api-key"] {
        if let Some(token) = headers.get(key).and_then(|v| v.to_str().ok()) {
            push(token);
        }
    }
    candidates.sort_by_key(|t| if t.starts_with("sk-gw-") { 0 } else { 1 });
    candidates
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelByteSpan {
    /// Byte offset of the opening `"` of the JSON string value for top-level `"model"`.
    pub value_start: usize,
    /// Byte offset right after the closing `"` of the JSON string value.
    pub value_end: usize,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestModelSpan {
    Json(ModelByteSpan),
    Multipart { value_start: usize, value_end: usize },
}
pub fn extract_request_model(body: &[u8], content_type: Option<&str>) -> (Option<String>, Option<RequestModelSpan>) {
    if let Some(content_type) = content_type.filter(|value| value.split(';').next().is_some_and(|media_type| media_type.trim().eq_ignore_ascii_case("multipart/form-data"))) {
        return extract_multipart_model(body, content_type);
    }
    let (model, span) = extract_top_level_model(body);
    (model, span.map(RequestModelSpan::Json))
}
pub fn replace_request_model_bytes(body: &Bytes, span: Option<RequestModelSpan>, new_model: &str) -> Bytes {
    match span {
        Some(RequestModelSpan::Json(span)) => replace_model_bytes(body, Some(span), new_model),
        Some(RequestModelSpan::Multipart { value_start, value_end }) => replace_bytes_range(body, value_start, value_end, new_model.as_bytes()),
        None => body.clone(),
    }
}
fn extract_multipart_model(body: &[u8], content_type: &str) -> (Option<String>, Option<RequestModelSpan>) {
    let Some(boundary) = content_type.split(';').skip(1).find_map(|parameter| {
        let (name, value) = parameter.trim().split_once('=')?;
        (name.eq_ignore_ascii_case("boundary")).then(|| value.trim().trim_matches('"'))
    }) else {
        return (None, None);
    };
    if boundary.is_empty() {
        return (None, None);
    }
    let mut marker = b"--".to_vec();
    marker.extend_from_slice(boundary.as_bytes());
    let delimiter = [b"\r\n".as_slice(), marker.as_slice()].concat();
    let mut cursor = 0;
    while let Some(start) = find_bytes(body, &marker, cursor) {
        let headers_start = start + marker.len() + 2;
        if body.get(start + marker.len()..headers_start) != Some(b"\r\n") {
            break;
        }
        let Some(headers_end) = find_bytes(body, b"\r\n\r\n", headers_start) else { break };
        let value_start = headers_end + 4;
        let Some(value_end) = find_bytes(body, &delimiter, value_start) else { break };
        let headers = String::from_utf8_lossy(&body[headers_start..headers_end]).to_ascii_lowercase();
        if headers.contains("content-disposition:") && headers.contains("name=\"model\"") {
            let Ok(model) = std::str::from_utf8(&body[value_start..value_end]) else { return (None, None) };
            return (Some(model.to_string()), Some(RequestModelSpan::Multipart { value_start, value_end }));
        }
        cursor = value_end + 2;
    }
    (None, None)
}

fn find_bytes(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    haystack.get(from..)?.windows(needle.len()).position(|part| part == needle).map(|offset| from + offset)
}
fn replace_bytes_range(body: &Bytes, start: usize, end: usize, replacement: &[u8]) -> Bytes {
    let mut out = BytesMut::with_capacity(body.len() - (end - start) + replacement.len());
    out.extend_from_slice(&body[..start]);
    out.extend_from_slice(replacement);
    out.extend_from_slice(&body[end..]);
    out.freeze()
}
/// Find the first matching field without decoding nested objects, escaped strings or large payloads.
/// A non-string `model` is skipped so a subsequent string-valued model can still be selected.
fn top_level_value(body: &[u8], key: &[u8], string_only: bool) -> Option<usize> {
    let mut i = skip_ws(body, 0);
    if body.get(i)? != &b'{' {
        return None;
    }
    i += 1;
    loop {
        i = skip_ws(body, i);
        match body.get(i)? {
            b',' => {
                i += 1;
                continue;
            }
            b'"' => {}
            _ => return None,
        }
        let end = string_end(body, i)?;
        let field = &body[i + 1..end - 1];
        i = skip_ws(body, end);
        if body.get(i)? != &b':' {
            return None;
        }
        i = skip_ws(body, i + 1);
        if field == key && (!string_only || body.get(i)? == &b'"') {
            return Some(i);
        }
        i = skip_json_value(body, i)?;
    }
}

/// Extract the model and the exact UTF-8 byte span of its JSON string literal.
pub fn extract_top_level_model(body: &[u8]) -> (Option<String>, Option<ModelByteSpan>) {
    let Some(value_start) = top_level_value(body, b"model", true) else { return (None, None) };
    let Some(value_end) = string_end(body, value_start) else { return (None, None) };
    match serde_json::from_slice(&body[value_start..value_end]) {
        Ok(model) => (Some(model), Some(ModelByteSpan { value_start, value_end })),
        Err(_) => (None, None),
    }
}
/// Surgically splice a new JSON-encoded model string into the raw request bytes, preserving every other byte untouched.
pub fn replace_model_bytes(body: &Bytes, span: Option<ModelByteSpan>, new_model: &str) -> Bytes {
    let Some(span) = span else { return body.clone() };
    let encoded = serde_json::to_string(new_model).unwrap_or_else(|_| format!("\"{new_model}\""));
    replace_bytes_range(body, span.value_start, span.value_end, encoded.as_bytes())
}
/// Check for top-level `"stream": true` without parsing the entire payload.
pub fn request_wants_stream(body: &[u8]) -> bool {
    top_level_value(body, b"stream", false)
        .is_some_and(|i| body[i..].starts_with(b"true") && body.get(i + 4).is_none_or(|b| matches!(b, b',' | b'}' | b' ' | b'\t' | b'\r' | b'\n')))
}
/// Rewrite a streaming JSON request body to `"stream": false` for providers that do not support
/// upstream streaming, preserving all unknown fields. Removes `"stream_options"` on OpenAI Chat
/// requests because upstreams reject `stream_options` when `stream` is `false`.
pub fn disable_request_streaming(body: &Bytes, format: WireFormat) -> Option<Bytes> {
    if !matches!(format, WireFormat::OpenAiChat | WireFormat::OpenAiResponses | WireFormat::Anthropic) {
        return None;
    }
    if !request_wants_stream(body) {
        return None;
    }
    let Value::Object(mut obj) = serde_json::from_slice::<Value>(body).ok()? else { return None };
    if obj.get("stream").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    obj.insert("stream".to_string(), Value::Bool(false));
    if format == WireFormat::OpenAiChat {
        obj.remove("stream_options");
    }
    serde_json::to_vec(&Value::Object(obj)).ok().map(Bytes::from)
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\r' | b'\n') {
        i += 1;
    }
    i
}
/// End offset (exclusive) of a JSON string starting at its opening quote.
fn string_end(b: &[u8], start: usize) -> Option<usize> {
    let mut i = start + 1;
    loop {
        match b.get(i)? {
            b'\\' => i += 2,
            b'"' => return Some(i + 1),
            _ => i += 1,
        }
    }
}
fn skip_json_value(b: &[u8], mut i: usize) -> Option<usize> {
    let mut depth = 0;
    loop {
        match b.get(i)? {
            b'"' => i = string_end(b, i)?,
            b'{' | b'[' => {
                depth += 1;
                i += 1;
            }
            b'}' | b']' if depth > 0 => {
                depth -= 1;
                i += 1;
            }
            _ if depth == 0 => {
                while i < b.len() && !matches!(b[i], b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n') {
                    i += 1;
                }
            }
            _ => i += 1,
        }
        if depth == 0 {
            return Some(i);
        }
    }
}

/// Inspect only the envelope. Serde skips message content and image data, including base64 strings.
#[derive(serde::Deserialize)]
pub(super) struct ResponseMetadata {
    #[serde(default, deserialize_with = "optional_string")]
    pub id: Option<String>,
    error: Option<serde::de::IgnoredAny>,
    #[serde(default, rename = "type")]
    kind: Value,
    #[serde(default)]
    success: Value,
    pub usage: Option<Value>,
    #[serde(default, rename = "response", deserialize_with = "nested_usage")]
    pub nested_usage: Option<Value>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum OptionalStringValue {
    Text(String),
    Other(serde::de::IgnoredAny),
}
fn optional_string<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    use serde::Deserialize;
    Ok(match OptionalStringValue::deserialize(deserializer)? {
        OptionalStringValue::Text(value) => Some(value),
        OptionalStringValue::Other(_) => None,
    })
}

// Some providers put arbitrary extensions in "response". Only a map can supply nested usage.
// Skip unrelated fields, including image arrays, without copying the nested object.
fn nested_usage<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    use serde::de::{IgnoredAny, MapAccess, SeqAccess, Visitor};
    struct Usage;
    impl<'de> Visitor<'de> for Usage {
        type Value = Option<Value>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a JSON value")
        }
        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut usage = None;
            while let Some(key) = map.next_key::<String>()? {
                if key == "usage" {
                    usage = map.next_value()?;
                } else {
                    map.next_value::<IgnoredAny>()?;
                }
            }
            Ok(usage)
        }
        fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Self::Value, S::Error> {
            while seq.next_element::<IgnoredAny>()?.is_some() {}
            Ok(None)
        }
        fn visit_str<E>(self, _: &str) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }
    }
    d.deserialize_any(Usage)
}
impl ResponseMetadata {
    pub fn failed(&self) -> bool {
        self.error.is_some() || self.kind == "error" || self.kind == "response.failed" || self.success == false
    }
}

pub fn looks_like_json_error(text: &str) -> bool {
    let text = text.trim_start();
    text.starts_with('{') && serde_json::from_str::<ResponseMetadata>(text).is_ok_and(|response| response.failed())
}

/// Format-native JSON error response for clients (Claude Code, Codex, OpenAI/Anthropic SDKs).
pub fn error_response(format: WireFormat, status: u16, message: &str, err_type: &str, extra_headers: &[(&str, String)]) -> Response {
    let body = match format {
        WireFormat::Anthropic => json!({"type": "error", "error": { "type": err_type, "message": message }}),
        WireFormat::OpenAiChat | WireFormat::OpenAiResponses | WireFormat::OpenAiImageGeneration | WireFormat::OpenAiImageEdit => json!({
            "error": { "message": message, "type": err_type, "code": err_type }}),
    };
    let status_code = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
    let mut res = (status_code, axum::Json(body)).into_response();
    for (k, v) in extra_headers {
        if let (Ok(name), Ok(val)) = (HeaderName::from_bytes(k.as_bytes()), HeaderValue::from_str(v)) {
            res.headers_mut().insert(name, val);
        }
    }
    res
}

/// Explicit opt-in protocol translation (OpenAI Chat <-> Anthropic Messages) when a provider has
/// `protocol_mode = translate` and does not natively advertise the incoming client format.
pub fn translate_request_if_needed(client_format: WireFormat, target_format: WireFormat, path: &str, body: &Bytes) -> Option<(String, Bytes)> {
    if client_format == target_format {
        return None;
    }
    let val: Value = serde_json::from_slice(body).ok()?;
    let model = val.get("model")?.as_str()?;
    let mut out = json!({"model": model});
    let mut messages = Vec::new();
    let original = val["messages"].as_array().map_or(&[][..], Vec::as_slice);
    let target_path = match (client_format, target_format) {
        (WireFormat::OpenAiChat, WireFormat::Anthropic) => {
            out["max_tokens"] = json!(val.get("max_tokens").or_else(|| val.get("max_completion_tokens")).and_then(Value::as_u64).unwrap_or(4096));
            let mut system_parts = Vec::new();
            for msg in original {
                let role = msg["role"].as_str().unwrap_or("user");
                let content = msg.get("content").cloned().unwrap_or_else(|| json!(""));
                if role == "system" {
                    if let Value::String(s) = content {
                        system_parts.push(s);
                    }
                } else {
                    let role = if role == "assistant" { "assistant" } else { "user" };
                    messages.push(json!({ "role": role, "content": content }));
                }
            }
            if !system_parts.is_empty() {
                out["system"] = json!(system_parts.join("\n"));
            }
            "/v1/messages"
        }
        (WireFormat::Anthropic, WireFormat::OpenAiChat) if path == "/v1/messages" => {
            if let Some(system) = val["system"].as_str() {
                messages.push(json!({ "role": "system", "content": system }));
            }
            messages.extend_from_slice(original);
            if let Some(max_tokens) = val.get("max_tokens") {
                out["max_tokens"] = max_tokens.clone();
            }
            "/v1/chat/completions"
        }
        _ => return None,
    };
    out["messages"] = Value::Array(messages);
    for key in ["temperature", "stream"] {
        if let Some(value) = val.get(key) {
            out[key] = value.clone();
        }
    }
    Some((target_path.to_owned(), Bytes::from(serde_json::to_vec(&out).ok()?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn structural_model_extractor_ignores_nested_escaped_model_strings() {
        let payload =
            br#"{"messages":[{"role":"user","content":"here is \"model\":\"fake-model\" inside text"}],"extra_field":{"nested":true},"model":"claude-3-7-sonnet-20250219"}"#;
        let (model, span) = extract_top_level_model(payload);
        assert_eq!(model.as_deref(), Some("claude-3-7-sonnet-20250219"));
        let replaced = replace_model_bytes(&Bytes::from_static(payload), span, "claude-sonnet-mapped");
        let parsed: Value = serde_json::from_slice(&replaced).unwrap();
        assert_eq!(parsed["model"], "claude-sonnet-mapped");
        assert_eq!(parsed["extra_field"]["nested"], true);
        assert_eq!(parsed["messages"][0]["content"], r#"here is "model":"fake-model" inside text"#);
    }
    #[test]
    fn detects_image_endpoints_and_preserves_multipart_files_when_mapping_model() {
        assert_eq!(detect_format("/v1/images/generations"), WireFormat::OpenAiImageGeneration);
        assert_eq!(detect_format("/v1/images/edits"), WireFormat::OpenAiImageEdit);
        let body = Bytes::from_static(
            b"--abc\r\nContent-Disposition: form-data; name=\"image\"; filename=\"input.png\"\r\nContent-Type: image/png\r\n\r\n\x89PNG\r\n--abc\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\ndall-e-original\r\n--abc--\r\n",
        );
        let (model, span) = extract_request_model(&body, Some("multipart/form-data; boundary=abc"));
        assert_eq!(model.as_deref(), Some("dall-e-original"));
        let rewritten = replace_request_model_bytes(&body, span, "image-model-mapped");
        assert!(rewritten.windows(b"image-model-mapped".len()).any(|part| part == b"image-model-mapped"));
        assert!(rewritten.windows(4).any(|part| part == b"\x89PNG"));
        assert!(rewritten.windows(b"filename=\"input.png\"".len()).any(|part| part == b"filename=\"input.png\""));
    }
    #[test]
    fn looks_like_json_error_fast_paths_image_data_and_catches_errors() {
        assert!(!looks_like_json_error(r#"{"created":1700000000,"data":[{"b64_json":"AAAA"}]}"#));
        assert!(!looks_like_json_error(
            r#"{"id":"resp_123","object":"response","status":"completed","error":null,"output":[{"type":"message","content":[{"type":"output_text","text":"hi"}]}]}"#
        ));
        assert!(looks_like_json_error(r#"{"id":"resp_123","object":"response","status":"failed","error":{"code":"server_error","message":"boom"},"output":[]}"#));
        assert!(looks_like_json_error(r#"{"error":{"message":"insufficient quota"}}"#));
        assert!(looks_like_json_error(r#"{"error":{"message":"bad"},"data":[]}"#));
    }
    #[test]
    fn non_string_response_id_does_not_hide_embedded_errors() {
        assert!(looks_like_json_error(r#"{"id":123,"error":{"message":"overloaded"}}"#));
    }
    #[test]
    fn build_upstream_url_deduplicates_v1() {
        assert_eq!(build_upstream_url("https://relay.example.com/v1/", "/v1/messages", ""), "https://relay.example.com/v1/messages");
        assert_eq!(build_upstream_url("https://relay.example.com", "/v1/chat/completions", "?x=1"), "https://relay.example.com/v1/chat/completions?x=1");
    }
    #[test]
    fn request_wants_stream_scans_top_level_only() {
        assert!(request_wants_stream(br#"{"model":"gpt-5","stream":true,"messages":[]}"#));
        assert!(request_wants_stream(br#"{"messages":[{"content":"hello"}],"stream": true }"#));
        assert!(!request_wants_stream(br#"{"model":"gpt-5","stream":false}"#));
        assert!(!request_wants_stream(br#"{"model":"gpt-5","messages":[{"content":"\"stream\":true"}],"nested":{"stream":true}}"#));
        assert!(!request_wants_stream(br#"{"model":"gpt-5","stream":"true"}"#));
        assert!(!request_wants_stream(b"not json"));
    }
    #[test]
    fn disable_request_streaming_rewrites_and_preserves_unknown_fields() {
        let chat =
            Bytes::from_static(br#"{"model":"gpt-5","stream":true,"stream_options":{"include_usage":true},"extra":{"keep":42},"messages":[{"role":"user","content":"hi"}]}"#);
        let rewritten = disable_request_streaming(&chat, WireFormat::OpenAiChat).unwrap();
        let parsed: Value = serde_json::from_slice(&rewritten).unwrap();
        assert_eq!(parsed["stream"], false);
        assert!(parsed.get("stream_options").is_none());
        assert_eq!(parsed["extra"]["keep"], 42);
        assert_eq!(parsed["model"], "gpt-5");
        let responses = Bytes::from_static(br#"{"model":"gpt-5","stream":true,"reasoning":{"effort":"high"},"input":"hi"}"#);
        let rewritten_resp = disable_request_streaming(&responses, WireFormat::OpenAiResponses).unwrap();
        let parsed_resp: Value = serde_json::from_slice(&rewritten_resp).unwrap();
        assert_eq!(parsed_resp["stream"], false);
        assert_eq!(parsed_resp["reasoning"]["effort"], "high");
        let non_stream = Bytes::from_static(br#"{"model":"gpt-5","stream":false}"#);
        assert!(disable_request_streaming(&non_stream, WireFormat::OpenAiChat).is_none());
        assert!(disable_request_streaming(&chat, WireFormat::OpenAiImageGeneration).is_none());
    }
}
