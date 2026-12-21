use std::time::Duration;

use bytes::{Bytes, BytesMut};
use futures_util::{Stream, StreamExt};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::db::models::WireFormat;
use crate::domain::pricing::TokenUsage;

pub const MAX_PEEK_BYTES: usize = 16_384;
const MAX_USAGE_EVENT_BYTES: usize = 256 * 1024;
const MAX_IMAGE_USAGE_SCAN_BYTES: usize = 64 * 1024 * 1024;

// Serde skips unlisted fields, including the image array and base64 strings.
#[derive(Deserialize)]
struct ImageUsageEnvelope {
    usage: Option<Map<String, Value>>,
    response: Option<ImageResponse>,
}

#[derive(Deserialize)]
struct ImageResponse {
    usage: Option<Map<String, Value>>,
}

pub fn extract_image_usage(body: &[u8]) -> TokenUsage {
    if body.len() > MAX_IMAGE_USAGE_SCAN_BYTES {
        return TokenUsage::default();
    }
    let Ok(envelope) = serde_json::from_slice::<ImageUsageEnvelope>(body) else {
        return TokenUsage::default();
    };
    let Some(usage) = envelope.usage.or_else(|| envelope.response?.usage) else {
        return TokenUsage::default();
    };
    let chat = usage.contains_key("prompt_tokens") || usage.contains_key("completion_tokens");
    let counts = token_counts(&usage, chat);
    if counts.input.is_none() && counts.output.is_none() {
        return TokenUsage::default();
    }
    counts
}

/// Keep the SSE framing and JSON structure in the usage tap, replacing long
/// strings with empty ones. The original chunks go to the client untouched.
#[derive(Debug, Default)]
struct ImageSseFilter {
    in_string: bool,
    escaped: bool,
    string: Vec<u8>,
}

impl ImageSseFilter {
    fn compact(&mut self, bytes: &[u8], out: &mut Vec<u8>) {
        const MAX_FIELD_BYTES: usize = 128;
        for &byte in bytes {
            if byte == b'\n' || !self.in_string {
                self.in_string = byte == b'"';
                self.escaped = false;
                self.string.clear();
                out.push(byte);
            } else if byte == b'"' && !self.escaped {
                if self.string.len() <= MAX_FIELD_BYTES {
                    out.extend_from_slice(&self.string);
                }
                out.push(byte);
                self.in_string = false;
            } else {
                self.escaped = !self.escaped && byte == b'\\';
                if self.string.len() <= MAX_FIELD_BYTES {
                    self.string.push(byte);
                }
            }
        }
    }
}

/// Incremental UTF-8 decoder that cleanly handles multi-byte UTF-8 code points split across TCP chunks.
#[derive(Debug, Default)]
pub struct IncrementalUtf8 {
    pending: Vec<u8>,
}

impl IncrementalUtf8 {
    pub fn decode_chunk(&mut self, chunk: &[u8]) -> String {
        let mut combined;
        let slice: &[u8] = if self.pending.is_empty() {
            chunk
        } else {
            combined = std::mem::take(&mut self.pending);
            combined.extend_from_slice(chunk);
            &combined
        };

        let mut out = String::new();
        let mut rest = slice;
        loop {
            match std::str::from_utf8(rest) {
                Ok(valid) => {
                    out.push_str(valid);
                    break;
                }
                Err(e) => {
                    let valid_up_to = e.valid_up_to();
                    if valid_up_to > 0 {
                        // SAFETY: guaranteed valid UTF-8 by Utf8Error::valid_up_to
                        out.push_str(unsafe {
                            std::str::from_utf8_unchecked(&rest[..valid_up_to])
                        });
                    }
                    match e.error_len() {
                        Some(invalid_len) => {
                            out.push('\u{FFFD}');
                            rest = &rest[valid_up_to + invalid_len..];
                        }
                        None => {
                            // Incomplete multi-byte sequence at end of chunk; save for next chunk.
                            self.pending.extend_from_slice(&rest[valid_up_to..]);
                            break;
                        }
                    }
                }
            }
        }
        out
    }

    pub fn finish(&mut self) -> String {
        if self.pending.is_empty() {
            return String::new();
        }
        let leftover = std::mem::take(&mut self.pending);
        String::from_utf8_lossy(&leftover).into_owned()
    }
}

/// Find the first complete SSE event (delimited by `\n\n` or `\r\n\r\n`) that carries a `data:` line
/// or an explicit `event: error` header.
pub fn first_meaningful_event(text: &str) -> Option<String> {
    let normalized = if text.contains('\r') {
        text.replace("\r\n", "\n")
    } else {
        text.to_string()
    };
    let mut start = 0usize;
    while let Some(rel) = normalized[start..].find("\n\n") {
        let end = start + rel;
        let ev = &normalized[start..end];
        let has_data = ev.lines().any(|l| l.starts_with("data:"));
        let is_err_header = ev
            .lines()
            .any(|l| l.strip_prefix("event:").map(str::trim) == Some("error"));
        if has_data || is_err_header {
            return Some(ev.to_string());
        }
        start = end + 2;
    }
    None
}

/// Determine whether a parsed SSE event represents an upstream error embedded in HTTP 200.
pub fn is_error_event(ev: &str) -> bool {
    if ev
        .lines()
        .any(|l| l.strip_prefix("event:").map(str::trim) == Some("error"))
    {
        return true;
    }
    let data: String = ev
        .lines()
        .filter_map(|l| l.strip_prefix("data:").map(str::trim))
        .collect::<Vec<_>>()
        .join("\n");
    let trimmed = data.trim();
    if !trimmed.starts_with('{') {
        return false;
    }
    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        if val.get("error").is_some_and(|v| !v.is_null())
            || val.get("type").and_then(|v| v.as_str()) == Some("error")
        {
            return true;
        }
    }
    false
}

pub enum PeekOutcome<S> {
    /// Upstream returned an error inside HTTP 200 SSE; stream is dropped, safe to fail over.
    Error { head_text: String },
    /// Upstream returned real content; commit response and stream `head` followed by `rest`.
    Content { head: Bytes, rest: Option<S> },
}

/// Peek at the initial bytes of an upstream SSE stream before committing HTTP 200 headers to the client.
/// Enforces a peek timeout and `MAX_PEEK_BYTES` ceiling so a stalling relay fails over cleanly.
pub async fn peek_sse_stream<S, E>(
    mut stream: S,
    peek_timeout: Duration,
) -> Result<PeekOutcome<S>, String>
where
    S: Stream<Item = Result<Bytes, E>> + Unpin,
    E: std::fmt::Display,
{
    let mut head = BytesMut::new();
    let mut decoder = IncrementalUtf8::default();
    let mut text = String::new();
    let deadline = tokio::time::Instant::now() + peek_timeout;

    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(format!(
                "stream peek timeout after {} ms",
                peek_timeout.as_millis()
            ));
        }
        let next = tokio::time::timeout(remaining, stream.next())
            .await
            .map_err(|_| format!("stream peek timeout after {} ms", peek_timeout.as_millis()))?;

        match next {
            None => {
                text.push_str(&decoder.finish());
                let trimmed = text.trim();
                let ev = first_meaningful_event(&format!("{text}\n\n"));
                let is_err = trimmed.is_empty()
                    || ev.as_deref().is_some_and(is_error_event)
                    || (trimmed.starts_with('{') && trimmed.contains("\"error\""));
                if is_err && head.len() < MAX_PEEK_BYTES {
                    return Ok(PeekOutcome::Error { head_text: text });
                }
                return Ok(PeekOutcome::Content {
                    head: head.freeze(),
                    rest: None,
                });
            }
            Some(Err(e)) => {
                return Err(format!("upstream stream error during peek: {e}"));
            }
            Some(Ok(chunk)) => {
                head.extend_from_slice(&chunk);
                text.push_str(&decoder.decode_chunk(&chunk));
                if let Some(ev) = first_meaningful_event(&text) {
                    if is_error_event(&ev) {
                        return Ok(PeekOutcome::Error { head_text: text });
                    }
                    return Ok(PeekOutcome::Content {
                        head: head.freeze(),
                        rest: Some(stream),
                    });
                }
                if head.len() >= MAX_PEEK_BYTES {
                    return Ok(PeekOutcome::Content {
                        head: head.freeze(),
                        rest: Some(stream),
                    });
                }
            }
        }
    }
}

/// Convert a non-streaming 2xx JSON response into a spec-compliant SSE byte stream
/// when a streaming client targets a provider with `supports_streaming = false`.
pub fn synthesize_sse_from_json(format: WireFormat, body: &[u8]) -> Option<Bytes> {
    if matches!(
        format,
        WireFormat::OpenAiImageGeneration | WireFormat::OpenAiImageEdit
    ) {
        return None;
    }
    let Value::Object(obj) = serde_json::from_slice::<Value>(body).ok()? else {
        return None;
    };
    match format {
        WireFormat::OpenAiChat => synthesize_openai_chat_sse(&obj),
        WireFormat::OpenAiResponses => synthesize_openai_responses_sse(obj),
        WireFormat::Anthropic => synthesize_anthropic_sse(&obj),
        WireFormat::OpenAiImageGeneration | WireFormat::OpenAiImageEdit => None,
    }
}

fn push_sse_event(out: &mut String, event: Option<&str>, data: &Value) {
    if let Some(ev) = event {
        out.push_str("event: ");
        out.push_str(ev);
        out.push('\n');
    }
    if let Ok(json_str) = serde_json::to_string(data) {
        out.push_str("data: ");
        out.push_str(&json_str);
        out.push_str("\n\n");
    }
}

fn synthesize_openai_chat_sse(obj: &Map<String, Value>) -> Option<Bytes> {
    if !obj.contains_key("choices")
        && obj.get("object").and_then(Value::as_str) != Some("chat.completion")
    {
        return None;
    }
    let mut base = Map::new();
    if let Some(id) = obj.get("id") {
        base.insert("id".into(), id.clone());
    }
    base.insert("object".into(), json!("chat.completion.chunk"));
    if let Some(created) = obj.get("created") {
        base.insert("created".into(), created.clone());
    }
    if let Some(model) = obj.get("model") {
        base.insert("model".into(), model.clone());
    }
    if let Some(fp) = obj.get("system_fingerprint") {
        base.insert("system_fingerprint".into(), fp.clone());
    }
    if let Some(tier) = obj.get("service_tier") {
        base.insert("service_tier".into(), tier.clone());
    }

    let mut out = String::new();
    if let Some(choices) = obj.get("choices").and_then(Value::as_array) {
        if !choices.is_empty() {
            let mut delta_choices = Vec::with_capacity(choices.len());
            let mut finish_choices = Vec::with_capacity(choices.len());

            for (idx, choice) in choices.iter().enumerate() {
                let choice_index = choice
                    .get("index")
                    .and_then(Value::as_u64)
                    .unwrap_or(idx as u64);

                let mut delta = Map::new();
                if let Some(msg) = choice.get("message").and_then(Value::as_object) {
                    if !msg.contains_key("role") {
                        delta.insert("role".into(), json!("assistant"));
                    }
                    for (k, v) in msg {
                        if v.is_null() {
                            continue;
                        }
                        if k == "tool_calls" {
                            if let Some(calls) = v.as_array() {
                                let indexed: Vec<Value> = calls
                                    .iter()
                                    .enumerate()
                                    .map(|(tc_idx, tc)| {
                                        let mut tc = tc.clone();
                                        if let Some(tc_obj) = tc.as_object_mut() {
                                            tc_obj
                                                .entry("index".to_string())
                                                .or_insert_with(|| json!(tc_idx));
                                        }
                                        tc
                                    })
                                    .collect();
                                if !indexed.is_empty() {
                                    delta.insert(k.clone(), Value::Array(indexed));
                                }
                            }
                        } else {
                            delta.insert(k.clone(), v.clone());
                        }
                    }
                }
                if !delta.is_empty() {
                    delta_choices.push(json!({
                        "index": choice_index,
                        "delta": Value::Object(delta),
                        "logprobs": choice.get("logprobs").cloned().unwrap_or(Value::Null),
                        "finish_reason": Value::Null,
                    }));
                }

                let finish_reason = choice
                    .get("finish_reason")
                    .cloned()
                    .filter(|v| !v.is_null())
                    .unwrap_or_else(|| json!("stop"));
                finish_choices.push(json!({
                    "index": choice_index,
                    "delta": {},
                    "logprobs": Value::Null,
                    "finish_reason": finish_reason,
                }));
            }

            if !delta_choices.is_empty() {
                let mut chunk = base.clone();
                chunk.insert("choices".into(), Value::Array(delta_choices));
                push_sse_event(&mut out, None, &Value::Object(chunk));
            }
            let mut finish_chunk = base.clone();
            finish_chunk.insert("choices".into(), Value::Array(finish_choices));
            push_sse_event(&mut out, None, &Value::Object(finish_chunk));
        }
    }

    if let Some(usage) = obj.get("usage").filter(|v| !v.is_null()) {
        let mut usage_chunk = base;
        usage_chunk.insert("choices".into(), Value::Array(Vec::new()));
        usage_chunk.insert("usage".into(), usage.clone());
        push_sse_event(&mut out, None, &Value::Object(usage_chunk));
    }

    out.push_str("data: [DONE]\n\n");
    Some(Bytes::from(out))
}

fn synthesize_openai_responses_sse(obj: Map<String, Value>) -> Option<Bytes> {
    if !obj.contains_key("output")
        && !obj.contains_key("status")
        && obj.get("object").and_then(Value::as_str) != Some("response")
    {
        return None;
    }

    let mut out = String::new();
    let mut seq = 0u64;
    let mut emit = |ev_type: &str, mut payload: Map<String, Value>| {
        payload.insert("type".into(), json!(ev_type));
        payload.insert("sequence_number".into(), json!(seq));
        seq += 1;
        push_sse_event(&mut out, Some(ev_type), &Value::Object(payload));
    };

    let mut in_progress = obj.clone();
    in_progress.insert("status".into(), json!("in_progress"));
    in_progress.insert("output".into(), Value::Array(Vec::new()));
    in_progress.remove("usage");
    let in_progress_val = Value::Object(in_progress);

    let mut created_payload = Map::new();
    created_payload.insert("response".into(), in_progress_val.clone());
    emit("response.created", created_payload);

    let mut progress_payload = Map::new();
    progress_payload.insert("response".into(), in_progress_val);
    emit("response.in_progress", progress_payload);

    if let Some(items) = obj.get("output").and_then(Value::as_array) {
        for (output_index, raw_item) in items.iter().enumerate() {
            let mut full_item = raw_item.clone();
            let item_id = if let Some(item_obj) = full_item.as_object_mut() {
                if let Some(id) = item_obj.get("id").and_then(Value::as_str) {
                    id.to_string()
                } else {
                    let fallback = format!("item_{output_index}");
                    item_obj.insert("id".into(), json!(fallback));
                    fallback
                }
            } else {
                format!("item_{output_index}")
            };
            let item_type = full_item
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();

            let mut added_item = full_item.clone();
            if let Some(added_obj) = added_item.as_object_mut() {
                match item_type.as_str() {
                    "message" => {
                        added_obj.insert("status".into(), json!("in_progress"));
                        added_obj.insert("content".into(), Value::Array(Vec::new()));
                    }
                    "function_call" => {
                        added_obj.insert("status".into(), json!("in_progress"));
                        added_obj.insert("arguments".into(), json!(""));
                    }
                    "custom_tool_call" => {
                        added_obj.insert("status".into(), json!("in_progress"));
                        added_obj.insert("input".into(), json!(""));
                    }
                    "reasoning" => {
                        if added_obj.contains_key("summary") {
                            added_obj.insert("summary".into(), Value::Array(Vec::new()));
                        }
                        if added_obj.get("content").is_some_and(Value::is_array) {
                            added_obj.insert("content".into(), Value::Array(Vec::new()));
                        }
                    }
                    _ => {
                        if added_obj.contains_key("status") {
                            added_obj.insert("status".into(), json!("in_progress"));
                        }
                    }
                }
            }

            let mut added_ev = Map::new();
            added_ev.insert("output_index".into(), json!(output_index));
            added_ev.insert("item".into(), added_item);
            emit("response.output_item.added", added_ev);

            match item_type.as_str() {
                "message" => {
                    if let Some(parts) = full_item.get("content").and_then(Value::as_array) {
                        for (content_index, part) in parts.iter().enumerate() {
                            let part_type = part.get("type").and_then(Value::as_str).unwrap_or("");
                            match part_type {
                                "output_text" => {
                                    let text =
                                        part.get("text").and_then(Value::as_str).unwrap_or("");
                                    let mut empty_part = part.clone();
                                    if let Some(p_obj) = empty_part.as_object_mut() {
                                        p_obj.insert("text".into(), json!(""));
                                        p_obj
                                            .insert("annotations".into(), Value::Array(Vec::new()));
                                    }
                                    let mut p_added = Map::new();
                                    p_added.insert("item_id".into(), json!(item_id));
                                    p_added.insert("output_index".into(), json!(output_index));
                                    p_added.insert("content_index".into(), json!(content_index));
                                    p_added.insert("part".into(), empty_part);
                                    emit("response.content_part.added", p_added);

                                    if !text.is_empty() {
                                        let mut delta_ev = Map::new();
                                        delta_ev.insert("item_id".into(), json!(item_id));
                                        delta_ev.insert("output_index".into(), json!(output_index));
                                        delta_ev
                                            .insert("content_index".into(), json!(content_index));
                                        delta_ev.insert("delta".into(), json!(text));
                                        emit("response.output_text.delta", delta_ev);
                                    }

                                    let mut done_ev = Map::new();
                                    done_ev.insert("item_id".into(), json!(item_id));
                                    done_ev.insert("output_index".into(), json!(output_index));
                                    done_ev.insert("content_index".into(), json!(content_index));
                                    done_ev.insert("text".into(), json!(text));
                                    emit("response.output_text.done", done_ev);

                                    let mut p_done = Map::new();
                                    p_done.insert("item_id".into(), json!(item_id));
                                    p_done.insert("output_index".into(), json!(output_index));
                                    p_done.insert("content_index".into(), json!(content_index));
                                    p_done.insert("part".into(), part.clone());
                                    emit("response.content_part.done", p_done);
                                }
                                "refusal" => {
                                    let refusal =
                                        part.get("refusal").and_then(Value::as_str).unwrap_or("");
                                    let mut empty_part = part.clone();
                                    if let Some(p_obj) = empty_part.as_object_mut() {
                                        p_obj.insert("refusal".into(), json!(""));
                                    }
                                    let mut p_added = Map::new();
                                    p_added.insert("item_id".into(), json!(item_id));
                                    p_added.insert("output_index".into(), json!(output_index));
                                    p_added.insert("content_index".into(), json!(content_index));
                                    p_added.insert("part".into(), empty_part);
                                    emit("response.content_part.added", p_added);

                                    if !refusal.is_empty() {
                                        let mut delta_ev = Map::new();
                                        delta_ev.insert("item_id".into(), json!(item_id));
                                        delta_ev.insert("output_index".into(), json!(output_index));
                                        delta_ev
                                            .insert("content_index".into(), json!(content_index));
                                        delta_ev.insert("delta".into(), json!(refusal));
                                        emit("response.refusal.delta", delta_ev);
                                    }

                                    let mut done_ev = Map::new();
                                    done_ev.insert("item_id".into(), json!(item_id));
                                    done_ev.insert("output_index".into(), json!(output_index));
                                    done_ev.insert("content_index".into(), json!(content_index));
                                    done_ev.insert("refusal".into(), json!(refusal));
                                    emit("response.refusal.done", done_ev);

                                    let mut p_done = Map::new();
                                    p_done.insert("item_id".into(), json!(item_id));
                                    p_done.insert("output_index".into(), json!(output_index));
                                    p_done.insert("content_index".into(), json!(content_index));
                                    p_done.insert("part".into(), part.clone());
                                    emit("response.content_part.done", p_done);
                                }
                                _ => {
                                    let mut p_added = Map::new();
                                    p_added.insert("item_id".into(), json!(item_id));
                                    p_added.insert("output_index".into(), json!(output_index));
                                    p_added.insert("content_index".into(), json!(content_index));
                                    p_added.insert("part".into(), part.clone());
                                    emit("response.content_part.added", p_added);

                                    let mut p_done = Map::new();
                                    p_done.insert("item_id".into(), json!(item_id));
                                    p_done.insert("output_index".into(), json!(output_index));
                                    p_done.insert("content_index".into(), json!(content_index));
                                    p_done.insert("part".into(), part.clone());
                                    emit("response.content_part.done", p_done);
                                }
                            }
                        }
                    }
                }
                "function_call" => {
                    let args = full_item
                        .get("arguments")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if !args.is_empty() {
                        let mut delta_ev = Map::new();
                        delta_ev.insert("item_id".into(), json!(item_id));
                        delta_ev.insert("output_index".into(), json!(output_index));
                        delta_ev.insert("delta".into(), json!(args));
                        emit("response.function_call_arguments.delta", delta_ev);
                    }
                    let mut done_ev = Map::new();
                    done_ev.insert("item_id".into(), json!(item_id));
                    done_ev.insert("output_index".into(), json!(output_index));
                    done_ev.insert("arguments".into(), json!(args));
                    if let Some(name) = full_item.get("name") {
                        done_ev.insert("name".into(), name.clone());
                    }
                    emit("response.function_call_arguments.done", done_ev);
                }
                "custom_tool_call" => {
                    let input = full_item.get("input").and_then(Value::as_str).unwrap_or("");
                    if !input.is_empty() {
                        let mut delta_ev = Map::new();
                        delta_ev.insert("item_id".into(), json!(item_id));
                        delta_ev.insert("output_index".into(), json!(output_index));
                        delta_ev.insert("delta".into(), json!(input));
                        emit("response.custom_tool_call_input.delta", delta_ev);
                    }
                    let mut done_ev = Map::new();
                    done_ev.insert("item_id".into(), json!(item_id));
                    done_ev.insert("output_index".into(), json!(output_index));
                    done_ev.insert("input".into(), json!(input));
                    emit("response.custom_tool_call_input.done", done_ev);
                }
                "reasoning" => {
                    if let Some(summary) = full_item.get("summary").and_then(Value::as_array) {
                        for (summary_index, part) in summary.iter().enumerate() {
                            let text = part.get("text").and_then(Value::as_str).unwrap_or("");
                            let mut empty_part = part.clone();
                            if let Some(p_obj) = empty_part.as_object_mut() {
                                p_obj.insert("text".into(), json!(""));
                            }
                            let mut p_added = Map::new();
                            p_added.insert("item_id".into(), json!(item_id));
                            p_added.insert("output_index".into(), json!(output_index));
                            p_added.insert("summary_index".into(), json!(summary_index));
                            p_added.insert("part".into(), empty_part);
                            emit("response.reasoning_summary_part.added", p_added);

                            if !text.is_empty() {
                                let mut delta_ev = Map::new();
                                delta_ev.insert("item_id".into(), json!(item_id));
                                delta_ev.insert("output_index".into(), json!(output_index));
                                delta_ev.insert("summary_index".into(), json!(summary_index));
                                delta_ev.insert("delta".into(), json!(text));
                                emit("response.reasoning_summary_text.delta", delta_ev);
                            }

                            let mut done_ev = Map::new();
                            done_ev.insert("item_id".into(), json!(item_id));
                            done_ev.insert("output_index".into(), json!(output_index));
                            done_ev.insert("summary_index".into(), json!(summary_index));
                            done_ev.insert("text".into(), json!(text));
                            emit("response.reasoning_summary_text.done", done_ev);

                            let mut p_done = Map::new();
                            p_done.insert("item_id".into(), json!(item_id));
                            p_done.insert("output_index".into(), json!(output_index));
                            p_done.insert("summary_index".into(), json!(summary_index));
                            p_done.insert("part".into(), part.clone());
                            emit("response.reasoning_summary_part.done", p_done);
                        }
                    }
                    if let Some(content) = full_item.get("content").and_then(Value::as_array) {
                        for (content_index, part) in content.iter().enumerate() {
                            if let Some(text) = part.get("text").and_then(Value::as_str) {
                                if !text.is_empty() {
                                    let mut delta_ev = Map::new();
                                    delta_ev.insert("item_id".into(), json!(item_id));
                                    delta_ev.insert("output_index".into(), json!(output_index));
                                    delta_ev.insert("content_index".into(), json!(content_index));
                                    delta_ev.insert("delta".into(), json!(text));
                                    emit("response.reasoning_text.delta", delta_ev);
                                }
                                let mut done_ev = Map::new();
                                done_ev.insert("item_id".into(), json!(item_id));
                                done_ev.insert("output_index".into(), json!(output_index));
                                done_ev.insert("content_index".into(), json!(content_index));
                                done_ev.insert("text".into(), json!(text));
                                emit("response.reasoning_text.done", done_ev);
                            }
                        }
                    }
                }
                _ => {}
            }

            let mut item_done = Map::new();
            item_done.insert("output_index".into(), json!(output_index));
            item_done.insert("item".into(), full_item);
            emit("response.output_item.done", item_done);
        }
    }

    let terminal = match obj.get("status").and_then(Value::as_str) {
        Some("incomplete") => "response.incomplete",
        Some("failed") => "response.failed",
        _ => "response.completed",
    };
    let mut final_ev = Map::new();
    final_ev.insert("response".into(), Value::Object(obj));
    emit(terminal, final_ev);

    Some(Bytes::from(out))
}

fn synthesize_anthropic_sse(obj: &Map<String, Value>) -> Option<Bytes> {
    if !obj.contains_key("content") && obj.get("type").and_then(Value::as_str) != Some("message") {
        return None;
    }

    let mut out = String::new();
    let mut start_msg = obj.clone();
    start_msg.insert("content".into(), Value::Array(Vec::new()));
    start_msg.insert("stop_reason".into(), Value::Null);
    start_msg.insert("stop_sequence".into(), Value::Null);
    if let Some(usage) = start_msg.get_mut("usage").and_then(Value::as_object_mut) {
        usage.insert("output_tokens".into(), json!(0));
    }

    push_sse_event(
        &mut out,
        Some("message_start"),
        &json!({
            "type": "message_start",
            "message": Value::Object(start_msg),
        }),
    );

    if let Some(blocks) = obj.get("content").and_then(Value::as_array) {
        for (index, block) in blocks.iter().enumerate() {
            let block_type = block.get("type").and_then(Value::as_str).unwrap_or("");
            match block_type {
                "text" => {
                    let text = block.get("text").and_then(Value::as_str).unwrap_or("");
                    let mut start_block = json!({ "type": "text", "text": "" });
                    let citations = block.get("citations").and_then(Value::as_array);
                    if citations.is_some() {
                        if let Some(sb) = start_block.as_object_mut() {
                            sb.insert("citations".into(), Value::Array(Vec::new()));
                        }
                    }
                    push_sse_event(
                        &mut out,
                        Some("content_block_start"),
                        &json!({
                            "type": "content_block_start",
                            "index": index,
                            "content_block": start_block,
                        }),
                    );
                    if !text.is_empty() {
                        push_sse_event(
                            &mut out,
                            Some("content_block_delta"),
                            &json!({
                                "type": "content_block_delta",
                                "index": index,
                                "delta": { "type": "text_delta", "text": text },
                            }),
                        );
                    }
                    if let Some(cits) = citations {
                        for citation in cits {
                            push_sse_event(
                                &mut out,
                                Some("content_block_delta"),
                                &json!({
                                    "type": "content_block_delta",
                                    "index": index,
                                    "delta": { "type": "citations_delta", "citation": citation },
                                }),
                            );
                        }
                    }
                    push_sse_event(
                        &mut out,
                        Some("content_block_stop"),
                        &json!({ "type": "content_block_stop", "index": index }),
                    );
                }
                "thinking" => {
                    let thinking = block.get("thinking").and_then(Value::as_str).unwrap_or("");
                    let signature = block.get("signature").and_then(Value::as_str).unwrap_or("");
                    push_sse_event(
                        &mut out,
                        Some("content_block_start"),
                        &json!({
                            "type": "content_block_start",
                            "index": index,
                            "content_block": { "type": "thinking", "thinking": "" },
                        }),
                    );
                    if !thinking.is_empty() {
                        push_sse_event(
                            &mut out,
                            Some("content_block_delta"),
                            &json!({
                                "type": "content_block_delta",
                                "index": index,
                                "delta": { "type": "thinking_delta", "thinking": thinking },
                            }),
                        );
                    }
                    if !signature.is_empty() {
                        push_sse_event(
                            &mut out,
                            Some("content_block_delta"),
                            &json!({
                                "type": "content_block_delta",
                                "index": index,
                                "delta": { "type": "signature_delta", "signature": signature },
                            }),
                        );
                    }
                    push_sse_event(
                        &mut out,
                        Some("content_block_stop"),
                        &json!({ "type": "content_block_stop", "index": index }),
                    );
                }
                "tool_use" | "server_tool_use" => {
                    let mut start_block = block.clone();
                    if let Some(sb) = start_block.as_object_mut() {
                        sb.insert("input".into(), json!({}));
                    }
                    push_sse_event(
                        &mut out,
                        Some("content_block_start"),
                        &json!({
                            "type": "content_block_start",
                            "index": index,
                            "content_block": start_block,
                        }),
                    );
                    if let Some(input) = block.get("input") {
                        let partial_json =
                            serde_json::to_string(input).unwrap_or_else(|_| "{}".to_string());
                        push_sse_event(
                            &mut out,
                            Some("content_block_delta"),
                            &json!({
                                "type": "content_block_delta",
                                "index": index,
                                "delta": {
                                    "type": "input_json_delta",
                                    "partial_json": partial_json,
                                },
                            }),
                        );
                    }
                    push_sse_event(
                        &mut out,
                        Some("content_block_stop"),
                        &json!({ "type": "content_block_stop", "index": index }),
                    );
                }
                _ => {
                    push_sse_event(
                        &mut out,
                        Some("content_block_start"),
                        &json!({
                            "type": "content_block_start",
                            "index": index,
                            "content_block": block,
                        }),
                    );
                    push_sse_event(
                        &mut out,
                        Some("content_block_stop"),
                        &json!({ "type": "content_block_stop", "index": index }),
                    );
                }
            }
        }
    }

    let stop_reason = obj.get("stop_reason").cloned().unwrap_or(Value::Null);
    let stop_sequence = obj.get("stop_sequence").cloned().unwrap_or(Value::Null);
    let usage = obj
        .get("usage")
        .cloned()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({ "output_tokens": 0 }));
    push_sse_event(
        &mut out,
        Some("message_delta"),
        &json!({
            "type": "message_delta",
            "delta": {
                "stop_reason": stop_reason,
                "stop_sequence": stop_sequence,
            },
            "usage": usage,
        }),
    );
    push_sse_event(
        &mut out,
        Some("message_stop"),
        &json!({ "type": "message_stop" }),
    );

    Some(Bytes::from(out))
}

/// Lightweight streaming & non-streaming token usage extractor.
/// Skips chunks that do not contain `_tokens"` to keep overhead near zero on content deltas.
#[derive(Debug)]
pub struct UsageTap {
    format: WireFormat,
    pub usage: TokenUsage,
    pub has_final_usage: bool,
    decoder: IncrementalUtf8,
    pending: String,
    discard: bool,
    image_filter: ImageSseFilter,
}

impl UsageTap {
    pub fn new(format: WireFormat) -> Self {
        Self {
            format,
            usage: TokenUsage::default(),
            has_final_usage: false,
            decoder: IncrementalUtf8::default(),
            pending: String::new(),
            discard: false,
            image_filter: ImageSseFilter::default(),
        }
    }

    pub fn read_body(&mut self, text: &str) {
        self.read_payload(text, None);
    }

    pub fn feed_sse_bytes(&mut self, chunk: &[u8]) {
        if matches!(
            self.format,
            WireFormat::OpenAiImageGeneration | WireFormat::OpenAiImageEdit
        ) {
            let mut compact = Vec::new();
            for part in chunk.chunks(8192) {
                compact.clear();
                self.image_filter.compact(part, &mut compact);
                self.feed_event_bytes(&compact);
            }
        } else {
            self.feed_event_bytes(chunk);
        }
    }

    fn feed_event_bytes(&mut self, chunk: &[u8]) {
        if chunk.is_empty() {
            return;
        }
        let ends_event = chunk.ends_with(b"\n\n") || chunk.ends_with(b"\r\n\r\n");
        if self.pending.is_empty() && !self.discard && ends_event && !contains_tokens_marker(chunk)
        {
            return;
        }

        let decoded = self.decoder.decode_chunk(chunk);
        self.pending.push_str(&decoded);
        if self.pending.contains('\r') {
            self.pending = self.pending.replace("\r\n", "\n");
        }
        let mut start = 0usize;
        while let Some(rel) = self.pending[start..].find("\n\n") {
            let end = start + rel;
            if !self.discard && (end - start) <= MAX_USAGE_EVENT_BYTES {
                let event = &self.pending[start..end];
                if event.contains("_tokens\"") {
                    let mut event_type = String::new();
                    let mut data_lines = Vec::new();
                    for line in event.lines() {
                        if let Some(d) = line.strip_prefix("data:") {
                            data_lines.push(d.trim_start());
                        } else if let Some(ev) = line.strip_prefix("event:") {
                            event_type = ev.trim().to_string();
                        }
                    }
                    let payload = data_lines.join("\n");
                    self.read_payload(&payload, Some(&event_type));
                }
            }
            start = end + 2;
            self.discard = false;
        }

        if start > 0 {
            self.pending.drain(..start);
        }
        if self.pending.len() > MAX_USAGE_EVENT_BYTES {
            self.discard = true;
            let keep = self.pending.ends_with('\n');
            self.pending.clear();
            if keep {
                self.pending.push('\n');
            }
        }
    }

    pub fn finish_sse(&mut self) {
        let tail = self.decoder.finish();
        if !tail.is_empty() {
            self.pending.push_str(&tail);
        }
        if !self.discard && !self.pending.is_empty() && self.pending.contains("_tokens\"") {
            let mut event_type = String::new();
            let mut data_lines = Vec::new();
            for line in self.pending.lines() {
                if let Some(d) = line.strip_prefix("data:") {
                    data_lines.push(d.trim_start());
                } else if let Some(ev) = line.strip_prefix("event:") {
                    event_type = ev.trim().to_string();
                }
            }
            let payload = data_lines.join("\n");
            if !payload.is_empty() {
                self.read_payload(&payload, Some(&event_type));
            }
        }
        self.pending.clear();
    }

    fn read_payload(&mut self, text: &str, event_type: Option<&str>) {
        if matches!(
            self.format,
            WireFormat::OpenAiImageGeneration | WireFormat::OpenAiImageEdit
        ) {
            if event_type.is_some() {
                let usage = extract_image_usage(text.as_bytes());
                if usage.input.is_some() || usage.output.is_some() {
                    self.usage = usage;
                    self.has_final_usage = true;
                }
            }
            return;
        }
        if !text.contains("_tokens\"") {
            return;
        }
        let Ok(payload) = serde_json::from_str::<Value>(text) else {
            return;
        };
        let Some(obj) = payload.as_object() else {
            return;
        };
        let stream = event_type.is_some();
        let ev_type = obj
            .get("type")
            .and_then(|v| v.as_str())
            .or(event_type)
            .unwrap_or("");

        let candidate = match self.format {
            WireFormat::Anthropic => {
                if !stream || ev_type == "message_delta" {
                    obj.get("usage")
                } else if ev_type == "message_start" {
                    obj.get("message").and_then(|m| m.get("usage"))
                } else {
                    None
                }
            }
            WireFormat::OpenAiChat => obj.get("usage"),
            WireFormat::OpenAiImageGeneration | WireFormat::OpenAiImageEdit => None,
            WireFormat::OpenAiResponses => {
                if !stream || ev_type == "response.completed" || ev_type == "response.incomplete" {
                    if stream {
                        obj.get("response").and_then(|r| r.get("usage"))
                    } else {
                        obj.get("usage")
                            .or_else(|| obj.get("response").and_then(|r| r.get("usage")))
                    }
                } else {
                    None
                }
            }
        };

        let Some(usage) = candidate.and_then(|v| v.as_object()) else {
            return;
        };

        let TokenUsage {
            input,
            output,
            cache: cache_read,
            cache_write,
        } = token_counts(usage, self.format == WireFormat::OpenAiChat);
        if let Some(v) = input {
            self.usage.input = Some(v);
        }
        if let Some(v) = output {
            self.usage.output = Some(v);
        }
        if let Some(v) = cache_read {
            self.usage.cache = Some(v);
        }
        if let Some(v) = cache_write {
            self.usage.cache_write = Some(v);
        }

        if !stream
            || (output.is_some()
                && (self.format != WireFormat::Anthropic || ev_type == "message_delta"))
        {
            self.has_final_usage = true;
        }
    }
}

fn token_counts(usage: &Map<String, Value>, chat: bool) -> TokenUsage {
    let details = usage
        .get(if chat {
            "prompt_tokens_details"
        } else {
            "input_tokens_details"
        })
        .and_then(|v| v.as_object());

    let input = non_neg_int(usage.get(if chat {
        "prompt_tokens"
    } else {
        "input_tokens"
    }));
    let output = non_neg_int(usage.get(if chat {
        "completion_tokens"
    } else {
        "output_tokens"
    }));
    let cache_read = non_neg_int(usage.get("cache_read_input_tokens"))
        .or_else(|| details.and_then(|d| non_neg_int(d.get("cached_tokens"))))
        .or_else(|| non_neg_int(usage.get("cached_tokens")));
    let cache_write = [
        non_neg_int(usage.get("cache_creation_input_tokens")),
        non_neg_int(usage.get("cache_write_tokens")),
        non_neg_int(usage.get("cached_creation_tokens")),
        details.and_then(|d| non_neg_int(d.get("cache_write_tokens"))),
        details.and_then(|d| non_neg_int(d.get("cached_creation_tokens"))),
    ]
    .into_iter()
    .flatten()
    .max();

    TokenUsage {
        input,
        output,
        cache: cache_read,
        cache_write,
    }
}

fn contains_tokens_marker(buf: &[u8]) -> bool {
    const NEEDLE: &[u8] = b"_tokens\"";
    buf.windows(NEEDLE.len()).any(|w| w == NEEDLE)
}

fn non_neg_int(val: Option<&Value>) -> Option<i64> {
    val?.as_i64().filter(|&n| n >= 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::stream;

    #[test]
    fn incremental_utf8_handles_split_multibyte_chars() {
        let mut dec = IncrementalUtf8::default();
        let bytes = "你好世界🚀".as_bytes();
        let mut out = String::new();
        for b in bytes {
            out.push_str(&dec.decode_chunk(&[*b]));
        }
        out.push_str(&dec.finish());
        assert_eq!(out, "你好世界🚀");
    }

    #[tokio::test]
    async fn peek_detects_error_event_across_fragmented_chunks() {
        let chunks: Vec<Result<Bytes, std::io::Error>> = vec![
            Ok(Bytes::from_static(b": ping\n\n")),
            Ok(Bytes::from_static(b"event: err")),
            Ok(Bytes::from_static(
                "or\ndata: {\"error\":{\"message\":\"余额".as_bytes(),
            )),
            Ok(Bytes::from_static("不足\"}}\n\n".as_bytes())),
        ];
        let outcome = peek_sse_stream(stream::iter(chunks), Duration::from_secs(2))
            .await
            .unwrap();
        match outcome {
            PeekOutcome::Error { head_text } => assert!(head_text.contains("余额不足")),
            PeekOutcome::Content { .. } => panic!("expected error outcome"),
        }
    }

    #[test]
    fn usage_tap_extracts_anthropic_streaming_tokens() {
        let mut tap = UsageTap::new(WireFormat::Anthropic);
        tap.feed_sse_bytes(
            b"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":120,\"cache_read_input_tokens\":500,\"cache_creation_input_tokens\":80}}}\n\n",
        );
        tap.feed_sse_bytes(
            b"event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"hello\"}}\n\n",
        );
        tap.feed_sse_bytes(
            b"event: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":45}}\n\n",
        );
        tap.finish_sse();
        assert_eq!(tap.usage.input, Some(120));
        assert_eq!(tap.usage.output, Some(45));
        assert_eq!(tap.usage.cache, Some(500));
        assert_eq!(tap.usage.cache_write, Some(80));
        assert!(tap.has_final_usage);
    }

    #[test]
    fn synthesize_openai_chat_sse_emits_deltas_tool_calls_reasoning_usage_and_done() {
        let body = serde_json::to_vec(&json!({
            "id": "chatcmpl-123",
            "object": "chat.completion",
            "created": 1700000000,
            "model": "gemini-4-neon",
            "choices": [{
                "index": 0,
                "message": {
                    "role": "assistant",
                    "content": "Checking weather.",
                    "reasoning_content": "Need weather tool",
                    "refusal": null,
                    "tool_calls": [{
                        "id": "call_1",
                        "type": "function",
                        "function": {"name": "get_weather", "arguments": "{\"city\":\"NYC\"}"}
                    }]
                },
                "finish_reason": "tool_calls"
            }],
            "usage": {
                "prompt_tokens": 50,
                "completion_tokens": 25,
                "total_tokens": 75,
                "prompt_tokens_details": {"cached_tokens": 10}
            }
        }))
        .unwrap();

        let sse = synthesize_sse_from_json(WireFormat::OpenAiChat, &body).unwrap();
        let text = std::str::from_utf8(&sse).unwrap();
        assert!(text.ends_with("data: [DONE]\n\n"));

        let events: Vec<&str> = text
            .split("\n\n")
            .filter(|s| !s.trim().is_empty())
            .collect();
        assert_eq!(events.len(), 4);

        let chunk1: Value =
            serde_json::from_str(events[0].strip_prefix("data: ").unwrap()).unwrap();
        assert_eq!(chunk1["object"], "chat.completion.chunk");
        assert_eq!(chunk1["choices"][0]["delta"]["role"], "assistant");
        assert_eq!(
            chunk1["choices"][0]["delta"]["content"],
            "Checking weather."
        );
        assert_eq!(
            chunk1["choices"][0]["delta"]["reasoning_content"],
            "Need weather tool"
        );
        assert!(chunk1["choices"][0]["delta"].get("refusal").is_none());
        assert_eq!(chunk1["choices"][0]["delta"]["tool_calls"][0]["index"], 0);
        assert_eq!(
            chunk1["choices"][0]["delta"]["tool_calls"][0]["id"],
            "call_1"
        );
        assert!(chunk1["choices"][0]["finish_reason"].is_null());

        let chunk2: Value =
            serde_json::from_str(events[1].strip_prefix("data: ").unwrap()).unwrap();
        assert_eq!(chunk2["choices"][0]["finish_reason"], "tool_calls");

        let chunk3: Value =
            serde_json::from_str(events[2].strip_prefix("data: ").unwrap()).unwrap();
        assert_eq!(chunk3["choices"], json!([]));
        assert_eq!(chunk3["usage"]["completion_tokens"], 25);

        let mut tap = UsageTap::new(WireFormat::OpenAiChat);
        tap.feed_sse_bytes(&sse);
        tap.finish_sse();
        assert_eq!(tap.usage.input, Some(50));
        assert_eq!(tap.usage.output, Some(25));
        assert_eq!(tap.usage.cache, Some(10));
        assert!(tap.has_final_usage);
    }

    #[test]
    fn synthesize_openai_responses_sse_emits_full_event_lifecycle() {
        let body = serde_json::to_vec(&json!({
            "id": "resp_42",
            "object": "response",
            "created_at": 1700000000,
            "status": "completed",
            "model": "gpt-6.3-astra",
            "output": [
                {
                    "id": "rs_1",
                    "type": "reasoning",
                    "summary": [{"type": "summary_text", "text": "Plan step"}],
                    "content": [{"type": "reasoning_text", "text": "Detailed thought"}]
                },
                {
                    "id": "msg_1",
                    "type": "message",
                    "status": "completed",
                    "role": "assistant",
                    "content": [{"type": "output_text", "text": "Hello!", "annotations": []}]
                },
                {
                    "id": "fc_1",
                    "type": "function_call",
                    "status": "completed",
                    "call_id": "call_1",
                    "name": "read_file",
                    "arguments": "{\"path\":\"README.md\"}"
                },
                {
                    "id": "ctc_1",
                    "type": "custom_tool_call",
                    "status": "completed",
                    "call_id": "call_2",
                    "name": "apply_patch",
                    "input": "*** Begin Patch"
                }
            ],
            "usage": {
                "input_tokens": 120,
                "output_tokens": 45,
                "input_tokens_details": {"cached_tokens": 30}
            }
        }))
        .unwrap();

        let sse = synthesize_sse_from_json(WireFormat::OpenAiResponses, &body).unwrap();
        let text = std::str::from_utf8(&sse).unwrap();
        let blocks: Vec<&str> = text
            .split("\n\n")
            .filter(|s| !s.trim().is_empty())
            .collect();

        let mut parsed_events = Vec::new();
        for (expected_seq, block) in blocks.iter().enumerate() {
            let mut lines = block.lines();
            let ev_name = lines.next().unwrap().strip_prefix("event: ").unwrap();
            let data: Value =
                serde_json::from_str(lines.next().unwrap().strip_prefix("data: ").unwrap())
                    .unwrap();
            assert_eq!(data["type"], ev_name);
            assert_eq!(data["sequence_number"], expected_seq as u64);
            parsed_events.push((ev_name.to_string(), data));
        }

        assert_eq!(parsed_events.first().unwrap().0, "response.created");
        assert_eq!(parsed_events[1].0, "response.in_progress");
        assert_eq!(parsed_events.last().unwrap().0, "response.completed");
        assert!(parsed_events.iter().any(
            |(t, d)| t == "response.reasoning_summary_text.delta" && d["delta"] == "Plan step"
        ));
        assert!(parsed_events
            .iter()
            .any(|(t, d)| t == "response.output_text.delta" && d["delta"] == "Hello!"));
        assert!(parsed_events
            .iter()
            .any(|(t, d)| t == "response.function_call_arguments.delta"
                && d["delta"] == "{\"path\":\"README.md\"}"));
        assert!(parsed_events
            .iter()
            .any(|(t, d)| t == "response.custom_tool_call_input.delta"
                && d["delta"] == "*** Begin Patch"));

        let mut tap = UsageTap::new(WireFormat::OpenAiResponses);
        tap.feed_sse_bytes(&sse);
        tap.finish_sse();
        assert_eq!(tap.usage.input, Some(120));
        assert_eq!(tap.usage.output, Some(45));
        assert_eq!(tap.usage.cache, Some(30));
        assert!(tap.has_final_usage);

        // Incomplete status maps to response.incomplete terminal event.
        let incomplete_body = serde_json::to_vec(&json!({
            "id": "resp_43",
            "object": "response",
            "status": "incomplete",
            "output": []
        }))
        .unwrap();
        let incomplete_sse =
            synthesize_sse_from_json(WireFormat::OpenAiResponses, &incomplete_body).unwrap();
        assert!(std::str::from_utf8(&incomplete_sse)
            .unwrap()
            .contains("event: response.incomplete\n"));
    }

    #[test]
    fn synthesize_anthropic_sse_emits_thinking_text_tool_use_and_usage() {
        let body = serde_json::to_vec(&json!({
            "id": "msg_1",
            "type": "message",
            "role": "assistant",
            "model": "claude-sonnet-5-5",
            "content": [
                {"type": "thinking", "thinking": "Let me reason", "signature": "sig_abc"},
                {"type": "redacted_thinking", "data": "opaque"},
                {"type": "text", "text": "Done.", "citations": [{"type": "char_location"}]},
                {"type": "tool_use", "id": "toolu_1", "name": "bash", "input": {"cmd": "ls"}}
            ],
            "stop_reason": "tool_use",
            "stop_sequence": null,
            "usage": {
                "input_tokens": 90,
                "output_tokens": 35,
                "cache_read_input_tokens": 40,
                "cache_creation_input_tokens": 15
            }
        }))
        .unwrap();

        let sse = synthesize_sse_from_json(WireFormat::Anthropic, &body).unwrap();
        let text = std::str::from_utf8(&sse).unwrap();
        let events: Vec<(&str, Value)> = text
            .split("\n\n")
            .filter(|s| !s.trim().is_empty())
            .map(|block| {
                let mut lines = block.lines();
                let ev = lines.next().unwrap().strip_prefix("event: ").unwrap();
                let data: Value =
                    serde_json::from_str(lines.next().unwrap().strip_prefix("data: ").unwrap())
                        .unwrap();
                (ev, data)
            })
            .collect();

        assert_eq!(events.first().unwrap().0, "message_start");
        assert_eq!(events.last().unwrap().0, "message_stop");
        assert!(events.iter().any(|(ev, d)| {
            *ev == "content_block_delta"
                && d["delta"]["type"] == "thinking_delta"
                && d["delta"]["thinking"] == "Let me reason"
        }));
        assert!(events.iter().any(|(ev, d)| {
            *ev == "content_block_delta"
                && d["delta"]["type"] == "signature_delta"
                && d["delta"]["signature"] == "sig_abc"
        }));
        assert!(events.iter().any(|(ev, d)| {
            *ev == "content_block_start"
                && d["content_block"]["type"] == "redacted_thinking"
                && d["content_block"]["data"] == "opaque"
        }));
        assert!(events.iter().any(|(ev, d)| {
            *ev == "content_block_delta"
                && d["delta"]["type"] == "text_delta"
                && d["delta"]["text"] == "Done."
        }));
        assert!(events.iter().any(|(ev, d)| {
            *ev == "content_block_delta" && d["delta"]["type"] == "citations_delta"
        }));
        assert!(events.iter().any(|(ev, d)| {
            *ev == "content_block_delta"
                && d["delta"]["type"] == "input_json_delta"
                && d["delta"]["partial_json"] == "{\"cmd\":\"ls\"}"
        }));
        assert!(events.iter().any(|(ev, d)| {
            *ev == "message_delta"
                && d["delta"]["stop_reason"] == "tool_use"
                && d["usage"]["output_tokens"] == 35
        }));

        let mut tap = UsageTap::new(WireFormat::Anthropic);
        tap.feed_sse_bytes(&sse);
        tap.finish_sse();
        assert_eq!(tap.usage.input, Some(90));
        assert_eq!(tap.usage.output, Some(35));
        assert_eq!(tap.usage.cache, Some(40));
        assert_eq!(tap.usage.cache_write, Some(15));
        assert!(tap.has_final_usage);
    }

    #[test]
    fn image_usage_extraction_skips_large_data_without_building_a_json_dom() {
        let image_data = "a".repeat(128 * 1024);
        let body = format!(
            "{{\"data\":[{{\"b64_json\":\"{image_data}\"}}],\"usage\":{{\"prompt_tokens\":7,\"completion_tokens\":3}}}}"
        );
        let usage = extract_image_usage(body.as_bytes());
        assert_eq!(usage.input, Some(7));
        assert_eq!(usage.output, Some(3));

        let responses_usage =
            extract_image_usage(br#"{"data":[],"usage":{"input_tokens":11,"output_tokens":4}}"#);
        assert_eq!(responses_usage.input, Some(11));
        assert_eq!(responses_usage.output, Some(4));

        let cache_only_alias_order = extract_image_usage(
            br#"{"data":[],"usage":{"input_tokens":11,"output_tokens":4,"cached_tokens":0}}"#,
        );
        assert_eq!(cache_only_alias_order.input, Some(11));
        assert_eq!(cache_only_alias_order.output, Some(4));
        assert_eq!(cache_only_alias_order.cache, Some(0));
    }

    #[test]
    fn image_sse_usage_is_read_after_a_large_inline_image() {
        let image_data = "a".repeat(300 * 1024);
        let payload = format!(
            "{{\"data\":[{{\"b64_json\":\"{image_data}\"}}],\"usage\":{{\"input_tokens\":11,\"output_tokens\":4}}}}"
        );
        let sse = format!("event: image_generation.completed\ndata: {payload}\n\n");
        let mut tap = UsageTap::new(WireFormat::OpenAiImageGeneration);
        for chunk in sse.as_bytes().chunks(37) {
            tap.feed_sse_bytes(chunk);
            assert!(
                tap.pending.len() < 1024,
                "image data should not be buffered"
            );
        }
        tap.finish_sse();

        assert_eq!(tap.usage.input, Some(11));
        assert_eq!(tap.usage.output, Some(4));
        assert!(tap.has_final_usage);
    }
}
