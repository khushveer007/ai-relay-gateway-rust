use super::affinity::{event_ids, MAX_CONTEXT_IDS};
use super::formats::ResponseMetadata;
use crate::db::models::WireFormat;
use crate::domain::pricing::TokenUsage;
use bytes::{Bytes, BytesMut};
use futures_util::{Stream, StreamExt};
use serde_json::{json, Map, Value};
use std::collections::VecDeque;
use std::time::Duration;
pub const MAX_PEEK_BYTES: usize = 16_384;
const MAX_USAGE_EVENT_BYTES: usize = 256 * 1024;
const MAX_IMAGE_USAGE_SCAN_BYTES: usize = 64 * 1024 * 1024;
impl ResponseMetadata {
    pub(super) fn usage(&self, format: WireFormat, size: usize) -> TokenUsage {
        use WireFormat::*;
        let image = matches!(format, OpenAiImageGeneration | OpenAiImageEdit);
        if image && size > MAX_IMAGE_USAGE_SCAN_BYTES {
            return TokenUsage::default();
        }
        let usage = match format {
            OpenAiChat | Anthropic => self.usage.as_ref(),
            _ => self.usage.as_ref().or(self.nested_usage.as_ref()),
        };
        let Some(usage) = usage.and_then(Value::as_object) else { return TokenUsage::default() };
        let chat = format == OpenAiChat || (image && (usage.contains_key("prompt_tokens") || usage.contains_key("completion_tokens")));
        let counts = token_counts(usage, chat);
        if image && counts.input.is_none() && counts.output.is_none() {
            TokenUsage::default()
        } else {
            counts
        }
    }
}
pub fn extract_image_usage(body: &[u8]) -> TokenUsage {
    if body.len() > MAX_IMAGE_USAGE_SCAN_BYTES {
        return TokenUsage::default();
    }
    serde_json::from_slice::<ResponseMetadata>(body).map(|m| m.usage(WireFormat::OpenAiImageGeneration, body.len())).unwrap_or_default()
}

/// Keep the SSE framing and JSON structure in the usage tap, replacing long strings with empty ones. The original chunks go to the client untouched.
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
        let mut joined = std::mem::take(&mut self.pending);
        let bytes = if joined.is_empty() {
            chunk
        } else {
            joined.extend_from_slice(chunk);
            &joined
        };
        let mut text = String::with_capacity(bytes.len());
        for part in bytes.utf8_chunks() {
            text.push_str(part.valid());
            let invalid = part.invalid();
            if !invalid.is_empty() {
                // Invalid sequences end at the first non-continuation byte. Only an incomplete sequence at the end belongs to the next chunk.
                if invalid.as_ptr_range().end == bytes.as_ptr_range().end && std::str::from_utf8(invalid).unwrap_err().error_len().is_none() {
                    self.pending.extend_from_slice(invalid);
                } else {
                    text.push(char::REPLACEMENT_CHARACTER);
                }
            }
        }
        text
    }
    pub fn finish(&mut self) -> String {
        String::from_utf8_lossy(&std::mem::take(&mut self.pending)).into_owned()
    }
}

/// A comment, empty data field or ping alone does not commit the response.
pub fn first_meaningful_event(text: &str) -> Option<String> {
    let normalized = text.contains('\r').then(|| text.replace("\r\n", "\n"));
    normalized
        .as_deref()
        .unwrap_or(text)
        .split_inclusive("\n\n")
        .filter_map(|event| event.strip_suffix("\n\n"))
        .find(|event| {
            event.lines().any(is_error_header) || (!is_ping_event(event) && event.lines().any(|line| line.strip_prefix("data:").is_some_and(|data| !data.trim().is_empty())))
        })
        .map(str::to_owned)
}
fn is_error_header(line: &str) -> bool {
    matches!(line.strip_prefix("event:").map(str::trim), Some("error" | "response.failed"))
}
fn is_ping_event(event: &str) -> bool {
    if event.lines().any(|line| matches!(line.strip_prefix("event:").map(str::trim), Some("ping" | "keepalive"))) {
        return true;
    }
    let data: String = event.lines().filter_map(|line| line.strip_prefix("data:").map(str::trim)).collect::<Vec<_>>().join("\n");
    serde_json::from_str::<Value>(&data).ok().and_then(|value| value.get("type").and_then(Value::as_str).map(|kind| matches!(kind, "ping" | "keepalive"))) == Some(true)
}
/// Determine whether a parsed SSE event represents an upstream error embedded in HTTP 200.
pub fn is_error_event(ev: &str) -> bool {
    if ev.lines().any(is_error_header) {
        return true;
    }
    let data: String = ev.lines().filter_map(|l| l.strip_prefix("data:").map(str::trim)).collect::<Vec<_>>().join("\n");
    let trimmed = data.trim();
    super::formats::looks_like_json_error(trimmed)
}
pub enum PeekOutcome<S> {
    /// Upstream returned an error inside HTTP 200 SSE; stream is dropped, safe to fail over.
    Error { head_text: String },
    /// Upstream returned real content; commit response and stream `head` followed by `rest`.
    Content { head: Bytes, rest: Option<S> },
}
/// Peek at the initial bytes of an upstream SSE stream before committing HTTP 200 headers to the client.
/// Enforces a peek timeout and `MAX_PEEK_BYTES` ceiling so a stalling relay fails over cleanly.
pub async fn peek_sse_stream<S, E>(mut stream: S, peek_timeout: Duration) -> Result<PeekOutcome<S>, String>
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
            return Err(format!("stream peek timeout after {} ms", peek_timeout.as_millis()));
        }
        let next = tokio::time::timeout(remaining, stream.next()).await.map_err(|_| format!("stream peek timeout after {} ms", peek_timeout.as_millis()))?;
        match next {
            None => {
                text.push_str(&decoder.finish());
                let trimmed = text.trim();
                let ev = first_meaningful_event(&format!("{text}\n\n"));
                let is_err = ev.as_deref().map_or_else(|| !trimmed.starts_with('{') || super::formats::looks_like_json_error(trimmed), is_error_event);
                if is_err && head.len() < MAX_PEEK_BYTES {
                    return Ok(PeekOutcome::Error { head_text: ev.unwrap_or(text) });
                }
                return Ok(PeekOutcome::Content { head: head.freeze(), rest: None });
            }
            Some(Err(e)) => {
                return Err(format!("upstream stream error during peek: {e}"));
            }
            Some(Ok(chunk)) => {
                head.extend_from_slice(&chunk);
                text.push_str(&decoder.decode_chunk(&chunk));
                if let Some(ev) = first_meaningful_event(&text) {
                    if is_error_event(&ev) {
                        return Ok(PeekOutcome::Error { head_text: ev });
                    }
                    return Ok(PeekOutcome::Content { head: head.freeze(), rest: Some(stream) });
                }
                if head.len() >= MAX_PEEK_BYTES {
                    return Ok(PeekOutcome::Content { head: head.freeze(), rest: Some(stream) });
                }
            }
        }
    }
}

/// Convert a non-streaming 2xx JSON response into a spec-compliant SSE byte stream
/// when a streaming client targets a provider with `supports_streaming = false`.
pub fn synthesize_sse_from_json(format: WireFormat, body: &[u8]) -> Option<Bytes> {
    if matches!(format, WireFormat::OpenAiImageGeneration | WireFormat::OpenAiImageEdit) {
        return None;
    }
    synthesize_sse(format, serde_json::from_slice(body).ok()?)
}
pub(super) fn synthesize_sse(format: WireFormat, value: Value) -> Option<Bytes> {
    let Value::Object(obj) = value else { return None };
    match format {
        WireFormat::OpenAiChat => synthesize_openai_chat_sse(&obj),
        WireFormat::OpenAiResponses => synthesize_openai_responses_sse(obj),
        WireFormat::Anthropic => synthesize_anthropic_sse(&obj),
        WireFormat::OpenAiImageGeneration | WireFormat::OpenAiImageEdit => None,
    }
}

fn push_sse_event(out: &mut String, event: Option<&str>, mut data: Value) {
    if let Some(name) = event {
        data["type"] = json!(name);
        out.push_str("event: ");
        out.push_str(name);
        out.push('\n');
    }
    out.push_str("data: ");
    out.push_str(&data.to_string());
    out.push_str("\n\n");
}
fn array(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}
fn synthesize_openai_chat_sse(obj: &Map<String, Value>) -> Option<Bytes> {
    if !obj.contains_key("choices") && obj.get("object").and_then(Value::as_str) != Some("chat.completion") {
        return None;
    }
    let mut base = json!({"object":"chat.completion.chunk"});
    for field in ["id", "created", "model", "system_fingerprint", "service_tier"] {
        if let Some(value) = obj.get(field) {
            base[field] = value.clone();
        }
    }
    let mut out = String::new();
    let mut deltas = Vec::new();
    let mut finishes = Vec::new();
    for (i, choice) in obj.get("choices").into_iter().flat_map(array).enumerate() {
        let index = choice["index"].as_u64().unwrap_or(i as u64);
        if let Some(mut delta) = choice["message"].as_object().cloned() {
            delta.entry("role").or_insert_with(|| json!("assistant"));
            delta.retain(|k, v| !v.is_null() && (k != "tool_calls" || !array(v).is_empty()));
            if let Some(calls) = delta.get_mut("tool_calls").and_then(Value::as_array_mut) {
                for (index, call) in calls.iter_mut().enumerate() {
                    if let Some(fields) = call.as_object_mut() {
                        fields.entry("index").or_insert_with(|| json!(index));
                    }
                }
            }
            if !delta.is_empty() {
                deltas.push(json!({"index": index, "delta": delta, "logprobs": choice["logprobs"], "finish_reason": null,}));
            }
        }
        let finish = choice.get("finish_reason").filter(|v| !v.is_null()).cloned().unwrap_or_else(|| json!("stop"));
        finishes.push(json!({"index": index, "delta": {}, "logprobs": null, "finish_reason": finish,}));
    }
    for choices in [deltas, finishes] {
        if !choices.is_empty() {
            let mut chunk = base.clone();
            chunk["choices"] = Value::Array(choices);
            push_sse_event(&mut out, None, chunk);
        }
    }
    if let Some(usage) = obj.get("usage").filter(|v| !v.is_null()) {
        base["choices"] = json!([]);
        base["usage"] = usage.clone();
        push_sse_event(&mut out, None, base);
    }
    out.push_str("data: [DONE]\n\n");
    Some(Bytes::from(out))
}

#[derive(Default)]
struct ResponseEvents {
    out: String,
    sequence: u64,
}
impl ResponseEvents {
    fn emit(&mut self, event: &str, mut data: Value) {
        data["sequence_number"] = json!(self.sequence);
        self.sequence += 1;
        push_sse_event(&mut self.out, Some(&format!("response.{event}")), data);
    }
    // Text, refusals and tool arguments all end with a done event, even for an empty value.
    fn value(&mut self, mut context: Value, event: &str, field: &str, source: &Value) {
        let text = source[field].as_str().unwrap_or_default();
        if !text.is_empty() {
            let mut delta = context.clone();
            delta["delta"] = json!(text);
            self.emit(&format!("{event}.delta"), delta);
        }
        context[field] = json!(text);
        if field == "arguments" {
            if let Some(name) = source.get("name") {
                context["name"] = name.clone();
            }
        }
        self.emit(&format!("{event}.done"), context);
    }
    fn part(&mut self, mut context: Value, part: &Value, summary: bool) {
        let (event, field, part_event) = if summary {
            ("reasoning_summary_text", "text", "reasoning_summary_part")
        } else {
            match part["type"].as_str() {
                Some("output_text") => ("output_text", "text", "content_part"),
                Some("refusal") => ("refusal", "refusal", "content_part"),
                _ => ("", "", "content_part"),
            }
        };
        let mut added = context.clone();
        added["part"] = part.clone();
        if !field.is_empty() && part.is_object() {
            added["part"][field] = json!("");
            if event == "output_text" {
                added["part"]["annotations"] = json!([]);
            }
        }
        self.emit(&format!("{part_event}.added"), added);
        if !field.is_empty() {
            self.value(context.clone(), event, field, part);
        }
        context["part"] = part.clone();
        self.emit(&format!("{part_event}.done"), context);
    }
    fn item(&mut self, index: usize, mut item: Value) {
        let id = item["id"].as_str().map(str::to_owned).unwrap_or_else(|| format!("item_{index}"));
        if item.is_object() {
            item["id"] = json!(id);
        }
        let kind = item["type"].as_str().unwrap_or_default();
        let mut added = item.clone();
        match kind {
            "message" | "function_call" | "custom_tool_call" => {
                added["status"] = json!("in_progress");
                match kind {
                    "message" => added["content"] = json!([]),
                    "function_call" => added["arguments"] = json!(""),
                    _ => added["input"] = json!(""),
                }
            }
            "reasoning" => {
                if item.get("summary").is_some() {
                    added["summary"] = json!([]);
                }
                if item["content"].is_array() {
                    added["content"] = json!([]);
                }
            }
            _ if item.get("status").is_some() => added["status"] = json!("in_progress"),
            _ => {}
        }
        self.emit("output_item.added", json!({"output_index":index, "item":added}));
        let context = json!({"output_index": index, "item_id": id});
        match kind {
            "function_call" => self.value(context, "function_call_arguments", "arguments", &item),
            "custom_tool_call" => self.value(context, "custom_tool_call_input", "input", &item),
            "message" | "reasoning" => {
                if kind == "reasoning" {
                    for (i, part) in array(&item["summary"]).iter().enumerate() {
                        let mut fields = context.clone();
                        fields["summary_index"] = json!(i);
                        self.part(fields, part, true);
                    }
                }
                for (i, part) in array(&item["content"]).iter().enumerate() {
                    let mut fields = context.clone();
                    fields["content_index"] = json!(i);
                    if kind == "message" {
                        self.part(fields, part, false);
                    } else if part["text"].is_string() {
                        self.value(fields, "reasoning_text", "text", part);
                    }
                }
            }
            _ => {}
        }
        self.emit("output_item.done", json!({"output_index":index, "item":item}));
    }
}

fn synthesize_openai_responses_sse(obj: Map<String, Value>) -> Option<Bytes> {
    if !obj.contains_key("output") && !obj.contains_key("status") && obj.get("object").and_then(Value::as_str) != Some("response") {
        return None;
    }
    let mut events = ResponseEvents::default();
    let mut in_progress = obj.clone();
    in_progress.insert("status".into(), json!("in_progress"));
    in_progress.insert("output".into(), json!([]));
    in_progress.remove("usage");
    let mut payload = json!({});
    payload["response"] = Value::Object(in_progress);
    events.emit("created", payload.clone());
    events.emit("in_progress", payload);
    for (index, item) in obj.get("output").into_iter().flat_map(array).enumerate() {
        events.item(index, item.clone());
    }
    let terminal = match obj.get("status").and_then(Value::as_str) {
        Some("incomplete") => "incomplete",
        Some("failed") => "failed",
        _ => "completed",
    };
    let mut payload = json!({});
    payload["response"] = Value::Object(obj);
    events.emit(terminal, payload);
    Some(Bytes::from(events.out))
}

fn synthesize_anthropic_sse(obj: &Map<String, Value>) -> Option<Bytes> {
    if !obj.contains_key("content") && obj.get("type").and_then(Value::as_str) != Some("message") {
        return None;
    }
    let mut out = String::new();
    let mut emit = |event: &str, payload| push_sse_event(&mut out, Some(event), payload);
    let mut start = Value::Object(obj.clone());
    start["content"] = json!([]);
    start["stop_reason"] = Value::Null;
    start["stop_sequence"] = Value::Null;
    if start["usage"].is_object() {
        start["usage"]["output_tokens"] = json!(0);
    }
    emit("message_start", json!({"message": start}));
    for (index, block) in obj.get("content").into_iter().flat_map(array).enumerate() {
        let kind = block["type"].as_str().unwrap_or_default();
        let start = match kind {
            "text" if block["citations"].is_array() => {
                json!({"type":"text", "text":"", "citations":[]})
            }
            "text" => json!({"type":"text", "text":""}),
            "thinking" => json!({"type":"thinking", "thinking":""}),
            "tool_use" | "server_tool_use" => {
                let mut start = block.clone();
                start["input"] = json!({});
                start
            }
            _ => block.clone(),
        };
        emit("content_block_start", json!({"index":index, "content_block":start}));
        let mut delta = |data| emit("content_block_delta", json!({"index":index,"delta":data}));
        match kind {
            "text" => {
                if let Some(text) = block["text"].as_str().filter(|s| !s.is_empty()) {
                    delta(json!({"type":"text_delta","text":text}));
                }
                for citation in array(&block["citations"]) {
                    delta(json!({"type":"citations_delta", "citation":citation}));
                }
            }
            "thinking" => {
                for key in ["thinking", "signature"] {
                    if let Some(value) = block[key].as_str().filter(|s| !s.is_empty()) {
                        delta(json!({"type":format!("{key}_delta"), (key):value}));
                    }
                }
            }
            "tool_use" | "server_tool_use" => {
                if let Some(input) = block.get("input") {
                    delta(json!({"type":"input_json_delta", "partial_json":input.to_string()}));
                }
            }
            _ => {}
        }
        emit("content_block_stop", json!({"index":index}));
    }
    let usage = obj.get("usage").filter(|v| v.is_object()).cloned().unwrap_or_else(|| json!({"output_tokens": 0}));
    emit("message_delta", json!({"delta": {"stop_reason":obj.get("stop_reason"), "stop_sequence":obj.get("stop_sequence")}, "usage":usage,}));
    emit("message_stop", json!({}));
    Some(Bytes::from(out))
}

/// Lightweight streaming & non-streaming token usage extractor. Skips chunks that do not contain `_tokens"` to keep overhead near zero on content deltas.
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
        if matches!(self.format, WireFormat::OpenAiImageGeneration | WireFormat::OpenAiImageEdit) {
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
        if self.pending.is_empty() && !self.discard && ends_event && !contains_tokens_marker(chunk) {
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
                self.read_event(start..end);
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
        self.pending.push_str(&self.decoder.finish());
        if !self.discard {
            self.read_event(0..self.pending.len());
        }
        self.pending.clear();
    }
    fn read_event(&mut self, range: std::ops::Range<usize>) {
        let event = &self.pending[range];
        if !event.contains("_tokens\"") {
            return;
        }
        let mut kind = String::new();
        let mut data = Vec::new();
        for line in event.lines() {
            if let Some(d) = line.strip_prefix("data:") {
                data.push(d.trim_start());
            } else if let Some(ev) = line.strip_prefix("event:") {
                kind = ev.trim().to_string();
            }
        }
        self.read_payload(&data.join("\n"), Some(&kind));
    }
    fn read_payload(&mut self, text: &str, event_type: Option<&str>) {
        if matches!(self.format, WireFormat::OpenAiImageGeneration | WireFormat::OpenAiImageEdit) {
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
        let Ok(payload) = serde_json::from_str::<Value>(text) else { return };
        let Some(obj) = payload.as_object() else { return };
        let stream = event_type.is_some();
        let ev_type = obj.get("type").and_then(|v| v.as_str()).or(event_type).unwrap_or("");
        use WireFormat::*;
        let candidate = match (self.format, stream, ev_type) {
            (OpenAiChat, _, _) | (Anthropic, false, _) | (Anthropic, true, "message_delta") => obj.get("usage"),
            (Anthropic, true, "message_start") => payload.pointer("/message/usage"),
            (OpenAiResponses, false, _) => obj.get("usage").or_else(|| payload.pointer("/response/usage")),
            (OpenAiResponses, true, "response.completed" | "response.incomplete") => payload.pointer("/response/usage"),
            _ => None,
        };
        let Some(usage) = candidate.and_then(Value::as_object) else { return };
        let TokenUsage { input, output, cache, cache_write } = token_counts(usage, self.format == OpenAiChat);
        self.usage.input = input.or(self.usage.input);
        self.usage.output = output.or(self.usage.output);
        self.usage.cache = cache.or(self.usage.cache);
        self.usage.cache_write = cache_write.or(self.usage.cache_write);
        if !stream || (output.is_some() && (self.format != WireFormat::Anthropic || ev_type == "message_delta")) {
            self.has_final_usage = true;
        }
    }
}

// shortcut: skip context events above 256 KiB, raise this if providers send larger encrypted items.
const MAX_RESPONSE_CONTEXT_EVENT_BYTES: usize = 256 * 1024;
fn has_response_context_marker(bytes: &[u8]) -> bool {
    [b"\"id\"".as_slice(), b"\"agent_message\"", b"\"encrypted_content\""].iter().any(|marker| bytes.windows(marker.len()).any(|window| window == *marker))
}
#[derive(Debug, Default)]
pub(super) struct ResponseContextTap {
    decoder: IncrementalUtf8,
    pending: String,
    discard: bool,
    seen: VecDeque<String>,
}
impl ResponseContextTap {
    fn unseen(&mut self, mut ids: Vec<String>) -> Vec<String> {
        ids.retain(|id| {
            if self.seen.contains(id) {
                return false;
            }
            if self.seen.len() == MAX_CONTEXT_IDS {
                self.seen.pop_front();
            }
            self.seen.push_back(id.clone());
            true
        });
        ids
    }
    pub fn feed_sse_bytes(&mut self, chunk: &[u8]) -> Vec<String> {
        if chunk.is_empty() {
            return Vec::new();
        }
        let ends_event = chunk.ends_with(b"\n\n") || chunk.ends_with(b"\r\n\r\n");
        if self.pending.is_empty() && self.decoder.pending.is_empty() && !self.discard && ends_event && !has_response_context_marker(chunk) {
            return Vec::new();
        }
        self.pending.push_str(&self.decoder.decode_chunk(chunk));
        if self.pending.contains('\r') {
            self.pending = self.pending.replace("\r\n", "\n");
        }
        let mut ids = Vec::new();
        let mut start = 0usize;
        while let Some(rel) = self.pending[start..].find("\n\n") {
            let end = start + rel;
            if !self.discard && end - start <= MAX_RESPONSE_CONTEXT_EVENT_BYTES {
                ids.extend(self.unseen(response_context_from_event(&self.pending[start..end])));
            }
            start = end + 2;
            self.discard = false;
        }
        if start > 0 {
            self.pending.drain(..start);
        }
        if self.pending.len() > MAX_RESPONSE_CONTEXT_EVENT_BYTES {
            self.discard = true;
            let keep = if self.pending.ends_with("\n\r") {
                "\n\r"
            } else if self.pending.ends_with('\r') {
                "\r"
            } else if self.pending.ends_with('\n') {
                "\n"
            } else {
                ""
            };
            self.pending.clear();
            self.pending.push_str(keep);
        }
        ids
    }
    pub fn finish(&mut self) -> Vec<String> {
        self.pending.push_str(&self.decoder.finish());
        if self.discard {
            Vec::new()
        } else {
            self.unseen(response_context_from_event(&self.pending))
        }
    }
}
fn response_context_from_event(event: &str) -> Vec<String> {
    if !has_response_context_marker(event.as_bytes()) {
        return Vec::new();
    }
    let data = event.lines().filter_map(|line| line.strip_prefix("data:").map(str::trim_start)).collect::<Vec<_>>().join("\n");
    event_ids(&data)
}

const MAX_STREAM_ERROR_EVENT_BYTES: usize = 256 * 1024;
fn has_stream_error_marker(bytes: &[u8]) -> bool {
    [b"error".as_slice(), b"response.failed", b"\"success\""].iter().any(|marker| bytes.windows(marker.len()).any(|window| window == *marker))
}

/// Lightweight streaming SSE error tap that captures embedded upstream errors (such as
/// `event: response.failed` or `event: error`) on committed HTTP 200 streams so request logs
/// do not silently report them as clean 200 OK completions.
#[derive(Debug, Default)]
pub struct StreamErrorTap {
    pub error: Option<String>,
    decoder: IncrementalUtf8,
    pending: String,
    discard: bool,
}
impl StreamErrorTap {
    pub fn feed_sse_bytes(&mut self, chunk: &[u8]) {
        if chunk.is_empty() {
            return;
        }
        let ends_event = chunk.ends_with(b"\n\n") || chunk.ends_with(b"\r\n\r\n");
        if self.pending.is_empty() && self.decoder.pending.is_empty() && !self.discard && ends_event && !has_stream_error_marker(chunk) {
            return;
        }
        self.pending.push_str(&self.decoder.decode_chunk(chunk));
        if self.pending.contains('\r') {
            self.pending = self.pending.replace("\r\n", "\n");
        }
        let mut start = 0usize;
        while let Some(rel) = self.pending[start..].find("\n\n") {
            let end = start + rel;
            if !self.discard && end - start <= MAX_STREAM_ERROR_EVENT_BYTES {
                if let Some(msg) = stream_error_from_event(&self.pending[start..end]) {
                    self.error = Some(msg);
                }
            }
            start = end + 2;
            self.discard = false;
        }
        if start > 0 {
            self.pending.drain(..start);
        }
        if self.pending.len() > MAX_STREAM_ERROR_EVENT_BYTES {
            self.discard = true;
            let keep = if self.pending.ends_with("\n\r") {
                "\n\r"
            } else if self.pending.ends_with('\r') {
                "\r"
            } else if self.pending.ends_with('\n') {
                "\n"
            } else {
                ""
            };
            self.pending.clear();
            self.pending.push_str(keep);
        }
    }
    pub fn finish(&mut self) {
        self.pending.push_str(&self.decoder.finish());
        if !self.discard {
            if let Some(msg) = stream_error_from_event(&self.pending) {
                self.error = Some(msg);
            }
        }
        self.pending.clear();
    }
}

fn stream_error_from_event(event: &str) -> Option<String> {
    let mut event_name = "";
    let mut data_lines = Vec::new();
    for line in event.lines() {
        if let Some(ev) = line.strip_prefix("event:") {
            event_name = ev.trim();
        } else if let Some(d) = line.strip_prefix("data:") {
            data_lines.push(d.trim_start());
        }
    }
    let is_err_event = matches!(event_name, "error" | "response.failed");
    if !is_err_event && (data_lines.is_empty() || !has_stream_error_marker(event.as_bytes())) {
        return None;
    }
    let data = data_lines.join("\n");
    let trimmed = data.trim();
    if !is_err_event && !super::formats::looks_like_json_error(trimmed) {
        return None;
    }
    let parsed = serde_json::from_str::<Value>(trimmed).ok();
    let payload_type = parsed.as_ref().and_then(|v| v.get("type")).and_then(Value::as_str);
    let prefix = if event_name == "response.failed" || payload_type == Some("response.failed") { "response.failed" } else { "stream error" };
    let detail = parsed.as_ref().and_then(|val| {
        let paths = ["/response/error/message", "/error/message", "/message", "/error/msg", "/msg", "/detail", "/response/error/code", "/error/code"];
        paths.iter().find_map(|p| val.pointer(p).and_then(Value::as_str)).map(str::trim).filter(|s| !s.is_empty())
    });
    let full = match detail {
        Some(msg) => format!("{prefix}: {msg}"),
        None => prefix.to_string(),
    };
    Some(full.chars().take(300).collect())
}

fn token_counts(usage: &Map<String, Value>, chat: bool) -> TokenUsage {
    let details = usage.get(if chat { "prompt_tokens_details" } else { "input_tokens_details" }).and_then(|v| v.as_object());
    let input = non_neg_int(usage.get(if chat { "prompt_tokens" } else { "input_tokens" }));
    let output = non_neg_int(usage.get(if chat { "completion_tokens" } else { "output_tokens" }));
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
    TokenUsage { input, output, cache: cache_read, cache_write }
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
    fn response_context_tap_handles_split_response_created_event() {
        let mut tap = ResponseContextTap::default();
        assert!(tap.feed_sse_bytes(b"event: response.created\ndata: {\"response\":{\"id\":\"resp-1\"}").is_empty());
        assert_eq!(tap.feed_sse_bytes(b"}\n\n"), ["response_id:resp-1"]);
    }
    #[test]
    fn response_context_tap_keeps_learning_after_its_window_fills() {
        let mut tap = ResponseContextTap::default();
        let first = b"data: {\"response\":{\"id\":\"first\"}}\n\n";
        assert_eq!(tap.feed_sse_bytes(first), ["response_id:first"]);
        for i in 0..MAX_CONTEXT_IDS / 2 {
            let event = json!({"item":{"type":"reasoning","id":format!("rs_{i}"),"encrypted_content":format!("opaque-{i}")}});
            tap.feed_sse_bytes(format!("data: {event}\n\n").as_bytes());
        }
        let late = b"data: {\"item\":{\"type\":\"reasoning\",\"id\":\"last\",\"encrypted_content\":\"late\"}}\n\n";
        assert_eq!(tap.feed_sse_bytes(late), [format!("encrypted_sha256:{}", crate::crypto::sha256_hex("late")), "item_id:last".into()]);
        assert!(tap.feed_sse_bytes(late).is_empty());
        assert_eq!(tap.feed_sse_bytes(first), ["response_id:first"]);
        assert_eq!(tap.seen.len(), MAX_CONTEXT_IDS);
    }
    #[test]
    fn response_context_tap_keeps_delimiter_after_oversized_event() {
        let mut tap = ResponseContextTap::default();
        let mut oversized = b"data: ".to_vec();
        oversized.extend(std::iter::repeat_n(b'x', MAX_RESPONSE_CONTEXT_EVENT_BYTES));
        oversized.push(b'\n');
        assert!(tap.feed_sse_bytes(&oversized).is_empty());
        let next = b"\nevent: response.output_item.done\ndata: {\"item\":{\"id\":\"agent-1\",\"type\":\"agent_message\"}}\n\n";
        assert_eq!(tap.feed_sse_bytes(next), ["item_id:agent-1"]);
    }
    #[test]
    fn response_context_tap_preserves_split_crlf_delimiter_after_oversized_event() {
        let mut tap = ResponseContextTap::default();
        let mut oversized = b"data: ".to_vec();
        oversized.extend(std::iter::repeat_n(b'x', MAX_RESPONSE_CONTEXT_EVENT_BYTES));
        oversized.extend_from_slice(b"\r\n\r");
        assert!(tap.feed_sse_bytes(&oversized).is_empty());
        let next = b"\nevent: response.output_item.done\r\ndata: {\"item\":{\"id\":\"agent-1\",\"type\":\"agent_message\",\"encrypted_content\":\"enc-1\"}}\r\n\r\n";
        let ids = tap.feed_sse_bytes(next);
        assert!(ids.contains(&format!("encrypted_sha256:{}", crate::crypto::sha256_hex("enc-1"))));
        assert!(ids.contains(&"item_id:agent-1".to_string()));
    }
    #[test]
    fn response_and_item_ids_use_distinct_affinity_tokens() {
        let ids = event_ids(r#"{"id":"evt_1","response":{"id":"resp_1","output":[{"id":"item_0","type":"agent_message","encrypted_content":"enc-1"}]}}"#);
        assert_eq!(ids.len(), 3);
        assert!(ids.contains(&"response_id:resp_1".to_string()));
        assert!(ids.contains(&"item_id:item_0".to_string()));
        assert!(!ids.contains(&"item_id:resp_1".to_string()));
    }
    #[test]
    fn null_and_empty_encrypted_context_do_not_pin_plain_items() {
        let ids =
            event_ids(r#"{"response":{"output":[{"id":"plain-id","type":"reasoning","encrypted_content":null},{"id":"empty-id","type":"encrypted_content","data":""}]}}"#);
        assert!(ids.is_empty());
    }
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
            Ok(Bytes::from_static("or\ndata: {\"error\":{\"message\":\"余额".as_bytes())),
            Ok(Bytes::from_static("不足\"}}\n\n".as_bytes())),
        ];
        let outcome = peek_sse_stream(stream::iter(chunks), Duration::from_secs(2)).await.unwrap();
        match outcome {
            PeekOutcome::Error { head_text } => assert!(head_text.contains("余额不足")),
            PeekOutcome::Content { .. } => panic!("expected error outcome"),
        }
    }
    #[test]
    fn first_meaningful_event_skips_data_only_ping() {
        let text = "data: {\"type\":\"ping\"}\n\nevent: response.failed\ndata: {\"type\":\"response.failed\"}\n\n";
        assert_eq!(first_meaningful_event(text).unwrap(), "event: response.failed\ndata: {\"type\":\"response.failed\"}");
        let keepalive = ":\n\ndata: {\"type\":\"keepalive\"}\n\nevent: error\ndata: {\"type\":\"error\",\"error\":{\"message\":\"boom\"}}\n\n";
        assert_eq!(first_meaningful_event(keepalive).unwrap(), "event: error\ndata: {\"type\":\"error\",\"error\":{\"message\":\"boom\"}}");
    }
    #[test]
    fn stream_error_tap_captures_response_failed_and_ignores_text_deltas() {
        let mut tap = StreamErrorTap::default();
        tap.feed_sse_bytes(
            b"event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\",\"error\":null}}\n\nevent: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"mention response.failed and \\\"error\\\":{\\\"message\\\":\\\"fake\\\"}\"}\n\n",
        );
        assert!(tap.error.is_none());
        tap.feed_sse_bytes(
            b"event: response.failed\ndata: {\"type\":\"response.failed\",\"response\":{\"status\":\"failed\",\"error\":{\"message\":\"Encrypted function output content could not be decrypted or decoded.\"}}}\n\n",
        );
        tap.finish();
        assert_eq!(tap.error.as_deref(), Some("response.failed: Encrypted function output content could not be decrypted or decoded."));

        let mut anth = StreamErrorTap::default();
        anth.feed_sse_bytes(b"event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n");
        anth.finish();
        assert_eq!(anth.error.as_deref(), Some("stream error: Overloaded"));

        // Spaced event headers and spaced data-only JSON errors must still be logged.
        let mut spaced_header = StreamErrorTap::default();
        spaced_header.feed_sse_bytes(b"event:  error\ndata: {\"message\":\"Overloaded\"}\n\n");
        spaced_header.finish();
        assert_eq!(spaced_header.error.as_deref(), Some("stream error: Overloaded"));

        let mut spaced_json = StreamErrorTap::default();
        spaced_json.feed_sse_bytes(b"data: { \"error\"  : { \"message\" : \"Spaced upstream error\" } }\n\n");
        spaced_json.finish();
        assert_eq!(spaced_json.error.as_deref(), Some("stream error: Spaced upstream error"));

        let mut success_false = StreamErrorTap::default();
        success_false.feed_sse_bytes(b"data: { \"success\" : false , \"msg\" : \"Quota exhausted\" }\n\n");
        success_false.finish();
        assert_eq!(success_false.error.as_deref(), Some("stream error: Quota exhausted"));

        // Split CRLF delimiter after an oversized event must still detect a subsequent failure.
        let mut split = StreamErrorTap::default();
        let mut oversized = b"data: ".to_vec();
        oversized.extend(std::iter::repeat_n(b'x', MAX_STREAM_ERROR_EVENT_BYTES));
        oversized.extend_from_slice(b"\r\n\r");
        split.feed_sse_bytes(&oversized);
        assert!(split.error.is_none());
        split.feed_sse_bytes(b"\nevent: response.failed\r\ndata: {\"type\":\"response.failed\",\"response\":{\"error\":{\"message\":\"boom\"}}}\r\n\r\n");
        split.finish();
        assert_eq!(split.error.as_deref(), Some("response.failed: boom"));
    }
    #[test]
    fn usage_tap_extracts_anthropic_streaming_tokens() {
        let mut tap = UsageTap::new(WireFormat::Anthropic);
        tap.feed_sse_bytes(
            b"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":120,\"cache_read_input_tokens\":500,\"cache_creation_input_tokens\":80}}}\n\n",
        );
        tap.feed_sse_bytes(b"event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"hello\"}}\n\n");
        tap.feed_sse_bytes(b"event: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":45}}\n\n");
        tap.finish_sse();
        assert_eq!(tap.usage.input, Some(120));
        assert_eq!(tap.usage.output, Some(45));
        assert_eq!(tap.usage.cache, Some(500));
        assert_eq!(tap.usage.cache_write, Some(80));
        assert!(tap.has_final_usage);
    }
    fn events(text: &str) -> Vec<(&str, Value)> {
        text.split("\n\n")
            .filter(|block| !block.trim().is_empty())
            .map(|block| {
                let mut lines = block.lines();
                let name = lines.next().unwrap().strip_prefix("event: ").unwrap();
                let data = serde_json::from_str(lines.next().unwrap().strip_prefix("data: ").unwrap()).unwrap();
                (name, data)
            })
            .collect()
    }
    fn check_usage(format: WireFormat, stream: &[u8], input: i64, output: i64, cache: i64) -> TokenUsage {
        let mut tap = UsageTap::new(format);
        tap.feed_sse_bytes(stream);
        tap.finish_sse();
        assert!(tap.has_final_usage);
        assert_eq!((tap.usage.input, tap.usage.output, tap.usage.cache), (Some(input), Some(output), Some(cache)));
        tap.usage
    }
    #[test]
    fn synthesize_openai_chat_sse_emits_deltas_tool_calls_reasoning_usage_and_done() {
        let body = serde_json::to_vec(&json!({"id": "chatcmpl-123", "object": "chat.completion", "created": 1700000000,
        "model": "gemini-4-neon", "choices": [{"index": 0, "message": {"role": "assistant", "content": "Checking weather.",
                "reasoning_content": "Need weather tool", "refusal": null, "tool_calls": [{"id": "call_1", "type": "function",
                    "function": {"name": "get_weather", "arguments": "{\"city\":\"NYC\"}"}}]}, "finish_reason": "tool_calls"}],
        "usage": {"prompt_tokens": 50, "completion_tokens": 25, "total_tokens": 75, "prompt_tokens_details": {"cached_tokens": 10}
        }}))
        .unwrap();
        let sse = synthesize_sse_from_json(WireFormat::OpenAiChat, &body).unwrap();
        let text = std::str::from_utf8(&sse).unwrap();
        assert!(text.ends_with("data: [DONE]\n\n"));
        let events: Vec<&str> = text.split("\n\n").filter(|s| !s.trim().is_empty()).collect();
        assert_eq!(events.len(), 4);
        let chunk = |i: usize| serde_json::from_str::<Value>(events[i].strip_prefix("data: ").unwrap()).unwrap();
        let chunk1 = chunk(0);
        let delta = &chunk1["choices"][0]["delta"];
        assert_eq!(chunk1["object"], "chat.completion.chunk");
        assert_eq!(delta["role"], "assistant");
        assert_eq!(delta["content"], "Checking weather.");
        assert_eq!(delta["reasoning_content"], "Need weather tool");
        assert!(delta.get("refusal").is_none());
        assert_eq!(delta["tool_calls"][0]["index"], 0);
        assert_eq!(delta["tool_calls"][0]["id"], "call_1");
        assert!(chunk1["choices"][0]["finish_reason"].is_null());
        let chunk2 = chunk(1);
        assert_eq!(chunk2["choices"][0]["finish_reason"], "tool_calls");
        let chunk3 = chunk(2);
        assert_eq!(chunk3["choices"], json!([]));
        assert_eq!(chunk3["usage"]["completion_tokens"], 25);
        check_usage(WireFormat::OpenAiChat, &sse, 50, 25, 10);
    }
    #[test]
    fn synthesize_openai_responses_sse_emits_full_event_lifecycle() {
        let body = serde_json::to_vec(&json!({"id": "resp_42", "object": "response", "created_at": 1700000000, "status": "completed",
            "model": "gpt-6.3-astra", "output": [{"id": "rs_1", "type": "reasoning",
                    "summary": [{"type": "summary_text", "text": "Plan step"}],
                    "content": [{"type": "reasoning_text", "text": "Detailed thought"}]}, {"id": "msg_1", "type": "message",
                    "status": "completed", "role": "assistant",
                    "content": [{"type": "output_text", "text": "Hello!", "annotations": []}]}, {"id": "fc_1",
                    "type": "function_call", "status": "completed", "call_id": "call_1", "name": "read_file",
                    "arguments": "{\"path\":\"README.md\"}"}, {"id": "ctc_1", "type": "custom_tool_call", "status": "completed",
                    "call_id": "call_2", "name": "apply_patch", "input": "*** Begin Patch"}], "usage": {"input_tokens": 120,
                "output_tokens": 45, "input_tokens_details": {"cached_tokens": 30}}}))
        .unwrap();
        let sse = synthesize_sse_from_json(WireFormat::OpenAiResponses, &body).unwrap();
        let text = std::str::from_utf8(&sse).unwrap();
        let parsed_events = events(text);
        for (sequence, (name, data)) in parsed_events.iter().enumerate() {
            assert_eq!(data["type"], *name);
            assert_eq!(data["sequence_number"], sequence as u64);
        }
        assert_eq!(parsed_events.first().unwrap().0, "response.created");
        assert_eq!(parsed_events[1].0, "response.in_progress");
        assert_eq!(parsed_events.last().unwrap().0, "response.completed");
        assert!(parsed_events.iter().any(|(t, d)| *t == "response.reasoning_summary_text.delta" && d["delta"] == "Plan step"));
        assert!(parsed_events.iter().any(|(t, d)| *t == "response.output_text.delta" && d["delta"] == "Hello!"));
        assert!(parsed_events.iter().any(|(t, d)| *t == "response.function_call_arguments.delta" && d["delta"] == "{\"path\":\"README.md\"}"));
        assert!(parsed_events.iter().any(|(t, d)| *t == "response.custom_tool_call_input.delta" && d["delta"] == "*** Begin Patch"));
        check_usage(WireFormat::OpenAiResponses, &sse, 120, 45, 30);
        // Incomplete status maps to response.incomplete terminal event.
        let incomplete_body = serde_json::to_vec(&json!({"id": "resp_43", "object": "response", "status": "incomplete", "output": []})).unwrap();
        let incomplete_sse = synthesize_sse_from_json(WireFormat::OpenAiResponses, &incomplete_body).unwrap();
        assert!(std::str::from_utf8(&incomplete_sse).unwrap().contains("event: response.incomplete\n"));
    }
    #[test]
    fn synthesize_anthropic_sse_emits_thinking_text_tool_use_and_usage() {
        let body = serde_json::to_vec(&json!({"id": "msg_1", "type": "message", "role": "assistant", "model": "claude-sonnet-5-5",
            "content": [{"type": "thinking", "thinking": "Let me reason", "signature": "sig_abc"},
                {"type": "redacted_thinking", "data": "opaque"},
                {"type": "text", "text": "Done.", "citations": [{"type": "char_location"}]},
                {"type": "tool_use", "id": "toolu_1", "name": "bash", "input": {"cmd": "ls"}}], "stop_reason": "tool_use",
            "stop_sequence": null, "usage": {"input_tokens": 90, "output_tokens": 35, "cache_read_input_tokens": 40,
                "cache_creation_input_tokens": 15}}))
        .unwrap();
        let sse = synthesize_sse_from_json(WireFormat::Anthropic, &body).unwrap();
        let text = std::str::from_utf8(&sse).unwrap();
        let events = events(text);
        assert_eq!(events.first().unwrap().0, "message_start");
        assert_eq!(events.last().unwrap().0, "message_stop");
        assert!(events.iter().any(|(ev, d)| { *ev == "content_block_delta" && d["delta"]["type"] == "thinking_delta" && d["delta"]["thinking"] == "Let me reason" }));
        assert!(events.iter().any(|(ev, d)| { *ev == "content_block_delta" && d["delta"]["type"] == "signature_delta" && d["delta"]["signature"] == "sig_abc" }));
        assert!(events.iter().any(|(ev, d)| { *ev == "content_block_start" && d["content_block"]["type"] == "redacted_thinking" && d["content_block"]["data"] == "opaque" }));
        assert!(events.iter().any(|(ev, d)| { *ev == "content_block_delta" && d["delta"]["type"] == "text_delta" && d["delta"]["text"] == "Done." }));
        assert!(events.iter().any(|(ev, d)| { *ev == "content_block_delta" && d["delta"]["type"] == "citations_delta" }));
        assert!(events.iter().any(|(ev, d)| { *ev == "content_block_delta" && d["delta"]["type"] == "input_json_delta" && d["delta"]["partial_json"] == "{\"cmd\":\"ls\"}" }));
        assert!(events.iter().any(|(ev, d)| { *ev == "message_delta" && d["delta"]["stop_reason"] == "tool_use" && d["usage"]["output_tokens"] == 35 }));
        assert_eq!(check_usage(WireFormat::Anthropic, &sse, 90, 35, 40).cache_write, Some(15));
    }
    #[test]
    fn image_usage_extraction_skips_large_data_without_building_a_json_dom() {
        let image_data = "a".repeat(128 * 1024);
        let body = format!("{{\"data\":[{{\"b64_json\":\"{image_data}\"}}],\"usage\":{{\"prompt_tokens\":7,\"completion_tokens\":3}}}}");
        let usage = extract_image_usage(body.as_bytes());
        assert_eq!(usage.input, Some(7));
        assert_eq!(usage.output, Some(3));
        let responses_usage = extract_image_usage(br#"{"data":[],"usage":{"input_tokens":11,"output_tokens":4}}"#);
        assert_eq!(responses_usage.input, Some(11));
        assert_eq!(responses_usage.output, Some(4));
        let cache_only_alias_order = extract_image_usage(br#"{"data":[],"usage":{"input_tokens":11,"output_tokens":4,"cached_tokens":0}}"#);
        assert_eq!(cache_only_alias_order.input, Some(11));
        assert_eq!(cache_only_alias_order.output, Some(4));
        assert_eq!(cache_only_alias_order.cache, Some(0));
    }
    #[test]
    fn image_sse_usage_is_read_after_a_large_inline_image() {
        let image_data = "a".repeat(300 * 1024);
        let payload = format!("{{\"data\":[{{\"b64_json\":\"{image_data}\"}}],\"usage\":{{\"input_tokens\":11,\"output_tokens\":4}}}}");
        let sse = format!("event: image_generation.completed\ndata: {payload}\n\n");
        let mut tap = UsageTap::new(WireFormat::OpenAiImageGeneration);
        for chunk in sse.as_bytes().chunks(37) {
            tap.feed_sse_bytes(chunk);
            assert!(tap.pending.len() < 1024, "image data should not be buffered");
        }
        tap.finish_sse();
        assert_eq!(tap.usage.input, Some(11));
        assert_eq!(tap.usage.output, Some(4));
        assert!(tap.has_final_usage);
    }
}
