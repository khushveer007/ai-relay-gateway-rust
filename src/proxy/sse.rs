use std::time::Duration;

use bytes::{Bytes, BytesMut};
use futures_util::{Stream, StreamExt};
use serde_json::Value;

use crate::db::models::WireFormat;
use crate::domain::pricing::TokenUsage;

pub const MAX_PEEK_BYTES: usize = 16_384;
const MAX_USAGE_EVENT_BYTES: usize = 256 * 1024;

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
        }
    }

    pub fn read_body(&mut self, text: &str) {
        self.read_payload(text, None);
    }

    pub fn feed_sse_bytes(&mut self, chunk: &[u8]) {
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

        let chat = self.format == WireFormat::OpenAiChat;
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
}
