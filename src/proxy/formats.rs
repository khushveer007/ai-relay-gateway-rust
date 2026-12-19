use std::collections::BTreeMap;

use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use bytes::{Bytes, BytesMut};
use serde_json::{json, Value};

use crate::db::models::WireFormat;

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

/// Join provider `base_url` with incoming path and optional query string (`?foo=bar`).
/// Accepts base URLs with or without a trailing `/v1`.
pub fn build_upstream_url(base_url: &str, path: &str, search: &str) -> String {
    let mut base = base_url.trim().trim_end_matches('/');
    if base.len() >= 3
        && base[base.len() - 3..].eq_ignore_ascii_case("/v1")
        && path.starts_with("/v1/")
    {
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

pub fn build_upstream_headers(
    incoming: &HeaderMap,
    target_format: WireFormat,
    api_key: &str,
    extra: &BTreeMap<String, String>,
) -> HeaderMap {
    let mut out = HeaderMap::new();
    for (name, value) in incoming {
        let lower = name.as_str().to_ascii_lowercase();
        if DROP_REQUEST_HEADERS.contains(&lower.as_str()) || lower.starts_with("cf-") {
            continue;
        }
        out.append(name.clone(), value.clone());
    }
    if let Ok(val) = HeaderValue::from_str(&format!("Bearer {api_key}")) {
        out.insert(axum::http::header::AUTHORIZATION, val);
    }
    if target_format == WireFormat::Anthropic {
        if let Ok(val) = HeaderValue::from_str(api_key) {
            out.insert(HeaderName::from_static("x-api-key"), val);
        }
        if !out.contains_key("anthropic-version") {
            out.insert(
                HeaderName::from_static("anthropic-version"),
                HeaderValue::from_static("2023-06-01"),
            );
        }
    }
    if !out.contains_key(axum::http::header::CONTENT_TYPE) {
        out.insert(
            axum::http::header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
    }
    for (k, v) in extra {
        if let (Ok(name), Ok(val)) = (
            HeaderName::from_bytes(k.trim().as_bytes()),
            HeaderValue::from_str(v.trim()),
        ) {
            out.insert(name, val);
        }
    }
    out
}

const DROP_RESPONSE_HEADERS: &[&str] = &[
    "content-length",
    "content-encoding",
    "transfer-encoding",
    "connection",
    "keep-alive",
    "set-cookie",
];

pub fn build_client_headers(upstream: &HeaderMap, extra: &[(&str, String)]) -> HeaderMap {
    let mut out = HeaderMap::new();
    for (name, value) in upstream {
        let lower = name.as_str().to_ascii_lowercase();
        if DROP_RESPONSE_HEADERS.contains(&lower.as_str()) || lower.starts_with("cf-") {
            continue;
        }
        out.append(name.clone(), value.clone());
    }
    for (k, v) in extra {
        let sanitized: String = v
            .chars()
            .map(|c| {
                if c.is_ascii() && c != '\r' && c != '\n' && c != '\0' {
                    c
                } else {
                    '?'
                }
            })
            .collect();
        if let (Ok(name), Ok(val)) = (
            HeaderName::from_bytes(k.as_bytes()),
            HeaderValue::from_str(&sanitized),
        ) {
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

    if let Some(auth) = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        let trimmed = auth.trim();
        if trimmed.len() > 7 && trimmed[..7].eq_ignore_ascii_case("bearer ") {
            push(&trimmed[7..]);
        }
    }
    if let Some(x) = headers.get("x-api-key").and_then(|v| v.to_str().ok()) {
        push(x);
    }
    if let Some(a) = headers.get("api-key").and_then(|v| v.to_str().ok()) {
        push(a);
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
    Multipart {
        value_start: usize,
        value_end: usize,
    },
}

pub fn extract_request_model(
    body: &[u8],
    content_type: Option<&str>,
) -> (Option<String>, Option<RequestModelSpan>) {
    if let Some(content_type) = content_type.filter(|value| {
        value.split(';').next().is_some_and(|media_type| {
            media_type
                .trim()
                .eq_ignore_ascii_case("multipart/form-data")
        })
    }) {
        return extract_multipart_model(body, content_type);
    }
    let (model, span) = extract_top_level_model(body);
    (model, span.map(RequestModelSpan::Json))
}

pub fn replace_request_model_bytes(
    body: &Bytes,
    span: Option<RequestModelSpan>,
    new_model: &str,
) -> Bytes {
    match span {
        Some(RequestModelSpan::Json(span)) => replace_model_bytes(body, Some(span), new_model),
        Some(RequestModelSpan::Multipart {
            value_start,
            value_end,
        }) => replace_bytes_range(body, value_start, value_end, new_model.as_bytes()),
        None => body.clone(),
    }
}

fn extract_multipart_model(
    body: &[u8],
    content_type: &str,
) -> (Option<String>, Option<RequestModelSpan>) {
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
        let Some(headers_end) = find_bytes(body, b"\r\n\r\n", headers_start) else {
            break;
        };
        let value_start = headers_end + 4;
        let Some(value_end) = find_bytes(body, &delimiter, value_start) else {
            break;
        };
        let headers =
            String::from_utf8_lossy(&body[headers_start..headers_end]).to_ascii_lowercase();
        if headers.contains("content-disposition:") && headers.contains("name=\"model\"") {
            let Ok(model) = std::str::from_utf8(&body[value_start..value_end]) else {
                return (None, None);
            };
            return (
                Some(model.to_string()),
                Some(RequestModelSpan::Multipart {
                    value_start,
                    value_end,
                }),
            );
        }
        cursor = value_end + 2;
    }
    (None, None)
}

fn find_bytes(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    haystack
        .get(from..)?
        .windows(needle.len())
        .position(|part| part == needle)
        .map(|offset| from + offset)
}

fn replace_bytes_range(body: &Bytes, start: usize, end: usize, replacement: &[u8]) -> Bytes {
    let mut out = BytesMut::with_capacity(body.len() - (end - start) + replacement.len());
    out.extend_from_slice(&body[..start]);
    out.extend_from_slice(replacement);
    out.extend_from_slice(&body[end..]);
    out.freeze()
}

/// Structural top-level JSON scanner that extracts `"model": "<value>"` and its exact UTF-8 byte span
/// without parsing the entire payload into a DOM and without false-positives on escaped quotes inside nested strings.
pub fn extract_top_level_model(body: &[u8]) -> (Option<String>, Option<ModelByteSpan>) {
    let mut i = skip_ws(body, 0);
    if i >= body.len() || body[i] != b'{' {
        return (None, None);
    }
    i += 1;

    loop {
        i = skip_ws(body, i);
        if i >= body.len() || body[i] == b'}' {
            return (None, None);
        }
        if body[i] == b',' {
            i += 1;
            continue;
        }
        if body[i] != b'"' {
            return (None, None);
        }
        let Some((key_start, key_end)) = scan_json_string(body, i) else {
            return (None, None);
        };
        let key_slice = &body[key_start + 1..key_end - 1];
        i = skip_ws(body, key_end);
        if i >= body.len() || body[i] != b':' {
            return (None, None);
        }
        i = skip_ws(body, i + 1);
        if i >= body.len() {
            return (None, None);
        }

        if key_slice == b"model" && body[i] == b'"' {
            if let Some((val_start, val_end)) = scan_json_string(body, i) {
                if let Ok(raw_json_str) = std::str::from_utf8(&body[val_start..val_end]) {
                    if let Ok(parsed) = serde_json::from_str::<String>(raw_json_str) {
                        return (
                            Some(parsed),
                            Some(ModelByteSpan {
                                value_start: val_start,
                                value_end: val_end,
                            }),
                        );
                    }
                }
            }
            return (None, None);
        }

        // Skip over the JSON value of this top-level field
        let Some(next) = skip_json_value(body, i) else {
            return (None, None);
        };
        i = next;
    }
}

/// Surgically splice a new JSON-encoded model string into the raw request bytes, preserving every other byte untouched.
pub fn replace_model_bytes(body: &Bytes, span: Option<ModelByteSpan>, new_model: &str) -> Bytes {
    let Some(span) = span else {
        return body.clone();
    };
    let encoded = serde_json::to_string(new_model).unwrap_or_else(|_| format!("\"{new_model}\""));
    let mut out =
        BytesMut::with_capacity(body.len() - (span.value_end - span.value_start) + encoded.len());
    out.extend_from_slice(&body[..span.value_start]);
    out.extend_from_slice(encoded.as_bytes());
    out.extend_from_slice(&body[span.value_end..]);
    out.freeze()
}

/// Structural top-level JSON scanner that reports whether `"stream": true` is set
/// without parsing the full request payload into a DOM.
pub fn request_wants_stream(body: &[u8]) -> bool {
    let mut i = skip_ws(body, 0);
    if i >= body.len() || body[i] != b'{' {
        return false;
    }
    i += 1;

    loop {
        i = skip_ws(body, i);
        if i >= body.len() || body[i] == b'}' {
            return false;
        }
        if body[i] == b',' {
            i += 1;
            continue;
        }
        if body[i] != b'"' {
            return false;
        }
        let Some((key_start, key_end)) = scan_json_string(body, i) else {
            return false;
        };
        let key_slice = &body[key_start + 1..key_end - 1];
        i = skip_ws(body, key_end);
        if i >= body.len() || body[i] != b':' {
            return false;
        }
        i = skip_ws(body, i + 1);
        if i >= body.len() {
            return false;
        }

        if key_slice == b"stream" {
            return body.get(i..i + 4) == Some(b"true")
                && body
                    .get(i + 4)
                    .is_none_or(|b| matches!(b, b',' | b'}' | b' ' | b'\t' | b'\r' | b'\n'));
        }

        let Some(next) = skip_json_value(body, i) else {
            return false;
        };
        i = next;
    }
}

/// Rewrite a streaming JSON request body to `"stream": false` for providers that do not support
/// upstream streaming, preserving all unknown fields. Removes `"stream_options"` on OpenAI Chat
/// requests because upstreams reject `stream_options` when `stream` is `false`.
pub fn disable_request_streaming(body: &Bytes, format: WireFormat) -> Option<Bytes> {
    if !matches!(
        format,
        WireFormat::OpenAiChat | WireFormat::OpenAiResponses | WireFormat::Anthropic
    ) {
        return None;
    }
    if !request_wants_stream(body) {
        return None;
    }
    let Value::Object(mut obj) = serde_json::from_slice::<Value>(body).ok()? else {
        return None;
    };
    if obj.get("stream").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    obj.insert("stream".to_string(), Value::Bool(false));
    if format == WireFormat::OpenAiChat {
        obj.remove("stream_options");
    }
    serde_json::to_vec(&Value::Object(obj))
        .ok()
        .map(Bytes::from)
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\r' | b'\n') {
        i += 1;
    }
    i
}

/// Given `b[start] == b'"'`, returns `(start, end_exclusive)` of the JSON string literal.
fn scan_json_string(b: &[u8], start: usize) -> Option<(usize, usize)> {
    let mut i = start + 1;
    while i < b.len() {
        match b[i] {
            b'\\' => {
                i += 2;
            }
            b'"' => return Some((start, i + 1)),
            _ => i += 1,
        }
    }
    None
}

fn skip_json_value(b: &[u8], start: usize) -> Option<usize> {
    let i = skip_ws(b, start);
    if i >= b.len() {
        return None;
    }
    match b[i] {
        b'"' => scan_json_string(b, i).map(|(_, end)| end),
        b'{' | b'[' => {
            let mut depth = 0usize;
            let mut cur = i;
            while cur < b.len() {
                match b[cur] {
                    b'"' => {
                        let (_, end) = scan_json_string(b, cur)?;
                        cur = end;
                    }
                    b'{' | b'[' => {
                        depth += 1;
                        cur += 1;
                    }
                    b'}' | b']' => {
                        depth -= 1;
                        cur += 1;
                        if depth == 0 {
                            return Some(cur);
                        }
                    }
                    _ => cur += 1,
                }
            }
            None
        }
        _ => {
            let mut cur = i;
            while cur < b.len()
                && !matches!(b[cur], b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n')
            {
                cur += 1;
            }
            Some(cur)
        }
    }
}

/// Detect whether a 2xx JSON response body is actually a relay error object.
pub fn looks_like_json_error(text: &str) -> bool {
    let trimmed = text.trim_start();
    if !trimmed.starts_with('{') {
        return false;
    }
    let head: String = trimmed.chars().take(300).collect();
    if head.contains("\"choices\"")
        || head.contains("\"content\":[")
        || head.contains("\"content\": [")
        || ((head.contains("\"data\":[") || head.contains("\"data\": ["))
            && !head.contains("\"error\""))
    {
        return false;
    }
    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        let has_error = val.get("error").is_some_and(|v| !v.is_null());
        if val.get("choices").is_some()
            || val.get("content").and_then(|v| v.as_array()).is_some()
            || (val.get("output").and_then(|v| v.as_array()).is_some() && !has_error)
            || (val.get("data").and_then(|v| v.as_array()).is_some() && !has_error)
        {
            return false;
        }
        if has_error
            || val.get("type").and_then(|v| v.as_str()) == Some("error")
            || val.get("success").and_then(|v| v.as_bool()) == Some(false)
        {
            return true;
        }
    }
    false
}

/// Format-native JSON error response for clients (Claude Code, Codex, OpenAI/Anthropic SDKs).
pub fn error_response(
    format: WireFormat,
    status: u16,
    message: &str,
    err_type: &str,
    extra_headers: &[(&str, String)],
) -> Response {
    let body = match format {
        WireFormat::Anthropic => json!({
            "type": "error",
            "error": { "type": err_type, "message": message }
        }),
        WireFormat::OpenAiChat
        | WireFormat::OpenAiResponses
        | WireFormat::OpenAiImageGeneration
        | WireFormat::OpenAiImageEdit => json!({
            "error": { "message": message, "type": err_type, "code": err_type }
        }),
    };
    let status_code = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
    let mut res = (status_code, axum::Json(body)).into_response();
    for (k, v) in extra_headers {
        if let (Ok(name), Ok(val)) = (
            HeaderName::from_bytes(k.as_bytes()),
            HeaderValue::from_str(v),
        ) {
            res.headers_mut().insert(name, val);
        }
    }
    res
}

/// Explicit opt-in protocol translation (OpenAI Chat <-> Anthropic Messages) when a provider has
/// `protocol_mode = translate` and does not natively advertise the incoming client format.
pub fn translate_request_if_needed(
    client_format: WireFormat,
    target_format: WireFormat,
    path: &str,
    body: &Bytes,
) -> Option<(String, Bytes)> {
    if client_format == target_format {
        return None;
    }
    let val: Value = serde_json::from_slice(body).ok()?;
    match (client_format, target_format) {
        (WireFormat::OpenAiChat, WireFormat::Anthropic) => {
            let model = val.get("model")?.as_str()?;
            let max_tokens = val
                .get("max_tokens")
                .or_else(|| val.get("max_completion_tokens"))
                .and_then(|v| v.as_u64())
                .unwrap_or(4096);
            let mut system_parts = Vec::new();
            let mut messages = Vec::new();
            if let Some(arr) = val.get("messages").and_then(|v| v.as_array()) {
                for msg in arr {
                    let role = msg.get("role").and_then(|v| v.as_str()).unwrap_or("user");
                    let content = msg
                        .get("content")
                        .cloned()
                        .unwrap_or(Value::String(String::new()));
                    if role == "system" {
                        if let Some(s) = content.as_str() {
                            system_parts.push(s.to_string());
                        }
                    } else {
                        let mapped_role = if role == "assistant" {
                            "assistant"
                        } else {
                            "user"
                        };
                        messages.push(json!({ "role": mapped_role, "content": content }));
                    }
                }
            }
            let mut out = serde_json::Map::new();
            out.insert("model".into(), json!(model));
            out.insert("max_tokens".into(), json!(max_tokens));
            out.insert("messages".into(), Value::Array(messages));
            if !system_parts.is_empty() {
                out.insert("system".into(), json!(system_parts.join("\n")));
            }
            if let Some(t) = val.get("temperature") {
                out.insert("temperature".into(), t.clone());
            }
            if let Some(s) = val.get("stream") {
                out.insert("stream".into(), s.clone());
            }
            let bytes = Bytes::from(serde_json::to_vec(&Value::Object(out)).ok()?);
            Some(("/v1/messages".to_string(), bytes))
        }
        (WireFormat::Anthropic, WireFormat::OpenAiChat) if path == "/v1/messages" => {
            let model = val.get("model")?.as_str()?;
            let mut messages = Vec::new();
            if let Some(sys) = val.get("system") {
                if let Some(s) = sys.as_str() {
                    messages.push(json!({ "role": "system", "content": s }));
                }
            }
            if let Some(arr) = val.get("messages").and_then(|v| v.as_array()) {
                for m in arr {
                    messages.push(m.clone());
                }
            }
            let mut out = serde_json::Map::new();
            out.insert("model".into(), json!(model));
            out.insert("messages".into(), Value::Array(messages));
            if let Some(mt) = val.get("max_tokens") {
                out.insert("max_tokens".into(), mt.clone());
            }
            if let Some(t) = val.get("temperature") {
                out.insert("temperature".into(), t.clone());
            }
            if let Some(s) = val.get("stream") {
                out.insert("stream".into(), s.clone());
            }
            let bytes = Bytes::from(serde_json::to_vec(&Value::Object(out)).ok()?);
            Some(("/v1/chat/completions".to_string(), bytes))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structural_model_extractor_ignores_nested_escaped_model_strings() {
        let payload = br#"{"messages":[{"role":"user","content":"here is \"model\":\"fake-model\" inside text"}],"extra_field":{"nested":true},"model":"claude-3-7-sonnet-20250219"}"#;
        let (model, span) = extract_top_level_model(payload);
        assert_eq!(model.as_deref(), Some("claude-3-7-sonnet-20250219"));
        let replaced =
            replace_model_bytes(&Bytes::from_static(payload), span, "claude-sonnet-mapped");
        let parsed: Value = serde_json::from_slice(&replaced).unwrap();
        assert_eq!(parsed["model"], "claude-sonnet-mapped");
        assert_eq!(parsed["extra_field"]["nested"], true);
        assert_eq!(
            parsed["messages"][0]["content"],
            r#"here is "model":"fake-model" inside text"#
        );
    }

    #[test]
    fn detects_image_endpoints_and_preserves_multipart_files_when_mapping_model() {
        assert_eq!(
            detect_format("/v1/images/generations"),
            WireFormat::OpenAiImageGeneration
        );
        assert_eq!(
            detect_format("/v1/images/edits"),
            WireFormat::OpenAiImageEdit
        );

        let body = Bytes::from_static(
            b"--abc\r\nContent-Disposition: form-data; name=\"image\"; filename=\"input.png\"\r\nContent-Type: image/png\r\n\r\n\x89PNG\r\n--abc\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\ndall-e-original\r\n--abc--\r\n",
        );
        let (model, span) = extract_request_model(&body, Some("multipart/form-data; boundary=abc"));
        assert_eq!(model.as_deref(), Some("dall-e-original"));
        let rewritten = replace_request_model_bytes(&body, span, "image-model-mapped");
        assert!(rewritten
            .windows(b"image-model-mapped".len())
            .any(|part| part == b"image-model-mapped"));
        assert!(rewritten.windows(4).any(|part| part == b"\x89PNG"));
        assert!(rewritten
            .windows(b"filename=\"input.png\"".len())
            .any(|part| part == b"filename=\"input.png\""));
    }

    #[test]
    fn looks_like_json_error_fast_paths_image_data_and_catches_errors() {
        assert!(!looks_like_json_error(
            r#"{"created":1700000000,"data":[{"b64_json":"AAAA"}]}"#
        ));
        assert!(!looks_like_json_error(
            r#"{"id":"resp_123","object":"response","status":"completed","error":null,"output":[{"type":"message","content":[{"type":"output_text","text":"hi"}]}]}"#
        ));
        assert!(looks_like_json_error(
            r#"{"id":"resp_123","object":"response","status":"failed","error":{"code":"server_error","message":"boom"},"output":[]}"#
        ));
        assert!(looks_like_json_error(
            r#"{"error":{"message":"insufficient quota"}}"#
        ));
        assert!(looks_like_json_error(
            r#"{"error":{"message":"bad"},"data":[]}"#
        ));
    }

    #[test]
    fn build_upstream_url_deduplicates_v1() {
        assert_eq!(
            build_upstream_url("https://relay.example.com/v1/", "/v1/messages", ""),
            "https://relay.example.com/v1/messages"
        );
        assert_eq!(
            build_upstream_url("https://relay.example.com", "/v1/chat/completions", "?x=1"),
            "https://relay.example.com/v1/chat/completions?x=1"
        );
    }

    #[test]
    fn request_wants_stream_scans_top_level_only() {
        assert!(request_wants_stream(
            br#"{"model":"gpt-5","stream":true,"messages":[]}"#
        ));
        assert!(request_wants_stream(
            br#"{"messages":[{"content":"hello"}],"stream": true }"#
        ));
        assert!(!request_wants_stream(
            br#"{"model":"gpt-5","stream":false}"#
        ));
        assert!(!request_wants_stream(
            br#"{"model":"gpt-5","messages":[{"content":"\"stream\":true"}],"nested":{"stream":true}}"#
        ));
        assert!(!request_wants_stream(
            br#"{"model":"gpt-5","stream":"true"}"#
        ));
        assert!(!request_wants_stream(b"not json"));
    }

    #[test]
    fn disable_request_streaming_rewrites_and_preserves_unknown_fields() {
        let chat = Bytes::from_static(
            br#"{"model":"gpt-5","stream":true,"stream_options":{"include_usage":true},"extra":{"keep":42},"messages":[{"role":"user","content":"hi"}]}"#,
        );
        let rewritten = disable_request_streaming(&chat, WireFormat::OpenAiChat).unwrap();
        let parsed: Value = serde_json::from_slice(&rewritten).unwrap();
        assert_eq!(parsed["stream"], false);
        assert!(parsed.get("stream_options").is_none());
        assert_eq!(parsed["extra"]["keep"], 42);
        assert_eq!(parsed["model"], "gpt-5");

        let responses = Bytes::from_static(
            br#"{"model":"gpt-5","stream":true,"reasoning":{"effort":"high"},"input":"hi"}"#,
        );
        let rewritten_resp =
            disable_request_streaming(&responses, WireFormat::OpenAiResponses).unwrap();
        let parsed_resp: Value = serde_json::from_slice(&rewritten_resp).unwrap();
        assert_eq!(parsed_resp["stream"], false);
        assert_eq!(parsed_resp["reasoning"]["effort"], "high");

        let non_stream = Bytes::from_static(br#"{"model":"gpt-5","stream":false}"#);
        assert!(disable_request_streaming(&non_stream, WireFormat::OpenAiChat).is_none());
        assert!(disable_request_streaming(&chat, WireFormat::OpenAiImageGeneration).is_none());
    }
}
