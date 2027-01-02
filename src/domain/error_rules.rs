use crate::db::models::{ErrorAction, ErrorRule, RuleOrigin};
use dashmap::DashMap;
use regex::{Regex, RegexBuilder};
use std::sync::OnceLock;
/// Priority for per-provider drop-list rules so they evaluate before normal rules (priority >= 0).
pub const DROP_LIST_PRIORITY: i64 = -1;
const MAX_REGEX_COMPILED_BYTES: usize = 256 * 1024;
const MAX_MATCH_SAMPLE_BYTES: usize = 16_384;
const REGEX_CACHE_LIMIT: usize = 512;
record! { Classification { action: ErrorAction, rule_id: Option<i64>, cooldown_s: Option<i64>, reason: String, }}
fn regex_cache() -> &'static DashMap<String, Option<Regex>> {
    static CACHE: OnceLock<DashMap<String, Option<Regex>>> = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}
/// Compile a case-insensitive linear-time Rust regex (mathematically immune to ReDoS).
pub fn compile_rule_regex(src: &str) -> Result<Regex, String> {
    RegexBuilder::new(src).case_insensitive(true).size_limit(MAX_REGEX_COMPILED_BYTES).dfa_size_limit(MAX_REGEX_COMPILED_BYTES).build().map_err(|e| e.to_string())
}
fn get_cached_regex(src: &str) -> Option<Regex> {
    let cache = regex_cache();
    if let Some(hit) = cache.get(src) {
        return hit.clone();
    }
    let compiled = compile_rule_regex(src).ok();
    if cache.len() >= REGEX_CACHE_LIMIT {
        cache.clear();
    }
    cache.insert(src.to_string(), compiled.clone());
    compiled
}
/// Normalize a status codes string ("403, 418 500-503" -> "403,418,500-503").
pub fn normalize_status_codes(input: &str) -> String {
    input.split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(",")
}
fn status_range(token: &str, strict: bool) -> Option<std::ops::RangeInclusive<u16>> {
    let parse = |s: &str| {
        if strict && s.len() != 3 {
            None
        } else {
            s.trim().parse::<u16>().ok()
        }
    };
    let (lo, hi) = token.split_once('-').unwrap_or((token, token));
    Some(parse(lo)?..=parse(hi)?)
}
pub fn validate_status_codes(input: &str, min_code: u16, max_code: u16) -> Result<String, String> {
    let norm = normalize_status_codes(input);
    for token in norm.split_terminator(',') {
        let range = status_range(token, true).ok_or("Enter codes like 403, 418 or 500-503.")?;
        if range.is_empty() {
            return Err("A range must go up, like 500-503.".into());
        }
        if *range.start() < min_code || *range.end() > max_code {
            return Err(format!("Use error codes from {min_code} to {max_code}."));
        }
    }
    Ok(norm)
}

/// Empty or wildcard specs match any HTTP status.
pub fn status_matches(spec: &str, status: u16) -> bool {
    let spec = spec.trim();
    matches!(spec, "" | "*") || spec.split(',').filter_map(|s| status_range(s, false)).any(|r| r.contains(&status))
}
/// Parse a `Retry-After` HTTP header (integer seconds or HTTP-date) into seconds (>= 1).
pub fn parse_retry_after(value: Option<&str>, now_unix_secs: i64) -> Option<i64> {
    let raw = value?.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(secs) = raw.parse::<f64>() {
        if secs.is_finite() {
            return Some((secs.ceil() as i64).clamp(1, 86_400));
        }
    }
    if let Ok(sys_time) = httpdate::parse_http_date(raw) {
        if let Ok(dur) = sys_time.duration_since(std::time::UNIX_EPOCH) {
            let delta = (dur.as_secs() as i64) - now_unix_secs;
            return Some(delta.clamp(1, 86_400));
        }
    }
    None
}

/// Extract clean error message from JSON or SSE `data:` response body.
fn read_error_text(body: &str) -> (String, String) {
    let trimmed = body.trim();
    let candidate = if trimmed.starts_with('{') { trimmed } else { trimmed.lines().find_map(|l| l.strip_prefix("data:").map(str::trim)).unwrap_or(trimmed) };
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(candidate) {
        let paths = ["/error/message", "/response/error/message", "/message", "/error/msg", "/msg", "/error", "/detail"];
        if let Some(m) = paths.iter().find_map(|p| val.pointer(p)?.as_str()).filter(|s| !s.is_empty()) {
            return (m.to_owned(), m.to_owned());
        }
        if let Some(s) = val.as_str() {
            return (s.to_string(), s.to_string());
        }
        return (String::new(), trimmed.to_string());
    }
    (body.to_string(), trimmed.to_string())
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut idx = max_bytes;
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    &s[..idx]
}
/// Classify an upstream error against prioritized provider-specific and global error rules.
/// `status == 0` represents network / timeout errors. `status == 200` represents an error embedded inside a 2xx body or SSE stream.
pub fn classify(rules: &[ErrorRule], provider_id: i64, status: u16, body: &str, _retry_after: Option<&str>) -> Classification {
    if status == 0 {
        let reason = if body.trim().is_empty() { "network error".to_string() } else { body.chars().take(300).collect() };
        return Classification { action: ErrorAction::UpstreamError, rule_id: None, cooldown_s: None, reason };
    }
    let (message, raw_reason) = read_error_text(body);
    let reason: String = if raw_reason.is_empty() { "empty response body".to_string() } else { raw_reason.chars().take(300).collect() };
    let sample = truncate_utf8(body, MAX_MATCH_SAMPLE_BYTES);
    let message_sample = truncate_utf8(&message, MAX_MATCH_SAMPLE_BYTES);
    // Rules are already sorted by scope, priority, and id. HTTP status filters never match embedded 2xx errors.
    let matched = rules.iter().find(|rule| {
        if !rule.enabled || rule.provider_id.is_some_and(|id| id != provider_id) {
            return false;
        }
        if !rule.status_codes.trim().is_empty() && (status < 300 || !status_matches(&rule.status_codes, status)) {
            return false;
        }
        let target = if rule.origin == RuleOrigin::DropList { message_sample } else { sample };
        match rule.body_regex.as_deref() {
            None | Some("") => true,
            Some(pattern) => get_cached_regex(pattern).is_some_and(|re| re.is_match(target)),
        }
    });
    let action = match matched {
        Some(rule) => rule.action,
        None if status == 429 => ErrorAction::RateLimited,
        None if (400..500).contains(&status) => ErrorAction::ClientError,
        None => ErrorAction::UpstreamError,
    };
    Classification { action, rule_id: matched.map(|r| r.id), cooldown_s: None, reason }
}
/// Escape literal operator text for drop-list regex matching.
pub fn escape_literal_regex(text: &str) -> String {
    regex::escape(text)
}
/// Returns `true` when an upstream balance error explicitly reports that a single request's
/// pre-authorized/estimated cost exceeded a strictly positive remaining balance
/// (e.g. `Insufficient balance (estimated ¥4.47, current ¥4.02); no fee was charged.`).
///
/// Unlike a genuinely depleted key (`current ¥0.00`, `overdue`, or `exceeded your current quota`),
/// the key still holds positive funds and remains usable for smaller requests or once concurrent in-flight pre-holds settle.
pub fn is_per_request_balance_shortfall(text: &str) -> bool {
    let sample = truncate_utf8(text, MAX_MATCH_SAMPLE_BYTES);
    let lower = sample.to_ascii_lowercase();
    if lower.contains("overdue") || sample.contains("欠费") {
        return false;
    }
    static EST_THEN_CUR_RE: OnceLock<Regex> = OnceLock::new();
    static CUR_THEN_EST_RE: OnceLock<Regex> = OnceLock::new();
    // Optional negative sign before or after currency token so both `-¥0.50` and `¥-0.50` parse as negative.
    let est_then_cur = EST_THEN_CUR_RE.get_or_init(|| {
        RegexBuilder::new(
            r"(?:(?:\b(?:estimated|required|needed)(?:\s+(?:cost|amount|quota))?)|预计(?:消耗)?|预估|预扣(?:费)?|需要)\s*[:：=]?\s*(?P<es1>-?)\s*(?:(?:CNY|RMB|USD|EUR|GBP|[¥￥$€£])\s*)?(?P<es2>-?)(?P<en>\d+(?:,\d{3})*(?:\.\d+)?)\s*(?:[,;，；/]\s*|\s+)(?:(?:\b(?:current|available|remaining)(?:\s+(?:balance|credit|credits|quota|funds))?)|当前(?:余额)?|可用(?:余额)?|剩余(?:余额|额度)?)\s*[:：=]?\s*(?P<cs1>-?)\s*(?:(?:CNY|RMB|USD|EUR|GBP|[¥￥$€£])\s*)?(?P<cs2>-?)(?P<cn>\d+(?:,\d{3})*(?:\.\d+)?)",
        )
        .case_insensitive(true)
        .build()
        .expect("valid est_then_cur regex")
    });
    let cur_then_est = CUR_THEN_EST_RE.get_or_init(|| {
        RegexBuilder::new(
            r"(?:(?:\b(?:current|available|remaining)(?:\s+(?:balance|credit|credits|quota|funds))?)|当前(?:余额)?|可用(?:余额)?|剩余(?:余额|额度)?)\s*[:：=]?\s*(?P<cs1>-?)\s*(?:(?:CNY|RMB|USD|EUR|GBP|[¥￥$€£])\s*)?(?P<cs2>-?)(?P<cn>\d+(?:,\d{3})*(?:\.\d+)?)\s*(?:[,;，；/]\s*|\s+)(?:(?:\b(?:estimated|required|needed)(?:\s+(?:cost|amount|quota))?)|预计(?:消耗)?|预估|预扣(?:费)?|需要)\s*[:：=]?\s*(?P<es1>-?)\s*(?:(?:CNY|RMB|USD|EUR|GBP|[¥￥$€£])\s*)?(?P<es2>-?)(?P<en>\d+(?:,\d{3})*(?:\.\d+)?)",
        )
        .case_insensitive(true)
        .build()
        .expect("valid cur_then_est regex")
    });
    let parse_amount = |caps: &regex::Captures<'_>, s1: &str, s2: &str, n: &str| -> Option<f64> {
        let negative = caps.name(s1).is_some_and(|m| m.as_str() == "-") || caps.name(s2).is_some_and(|m| m.as_str() == "-");
        let raw = caps.name(n)?.as_str();
        let val: f64 = if raw.contains(',') { raw.replace(',', "").parse().ok()? } else { raw.parse().ok()? };
        if !val.is_finite() {
            return None;
        }
        Some(if negative { -val } else { val })
    };
    for re in [est_then_cur, cur_then_est] {
        for caps in re.captures_iter(sample) {
            if let (Some(estimated), Some(current)) = (parse_amount(&caps, "es1", "es2", "en"), parse_amount(&caps, "cs1", "cs2", "cn")) {
                if current > 0.0 && estimated >= current {
                    return true;
                }
            }
        }
    }
    false
}
/// Returns `true` when an upstream `4xx` rejection reflects a provider-specific payload,
/// modality, turn-count, transport, or cross-provider encrypted-context limit rather than
/// a universally malformed client request.
///
/// The gateway never retries the rejecting provider for these responses, but may try
/// other providers on the route (or retry a temporarily rate-limited originating provider)
/// before surfacing the `4xx` to the client.
pub fn is_provider_specific_client_rejection(status: u16, reason: &str, body: &str) -> bool {
    if matches!(status, 413 | 426) {
        return true;
    }
    static PROVIDER_LIMIT_RE: OnceLock<Regex> = OnceLock::new();
    let re = PROVIDER_LIMIT_RE.get_or_init(|| {
        RegexBuilder::new(concat!(
            r"rejects?\s+images?\s+larger\s+than",
            r#"|\bimage(?:s|\s+size|\s+payload)?\b[^"\n]{0,40}\b(?:too\s+large|exceeds?(?:\s+the)?\s+(?:max(?:imum)?|allowed|size)?\s*(?:size|limit)|larger\s+than|over\s+the\s+limit)\b"#,
            r"|\b(?:max(?:imum)?|allowed)\s+image\s+(?:size|bytes)\b",
            r"|does\s+not\s+support\s+(?:image|images|audio|video|file|files|pdf|vision|multimodal)\s+input",
            r#"|input_(?:image|audio|file)[^"\n]{0,30}(?:not\s+supported|unsupported|暂不支持)"#,
            r"|暂时不能发图片",
            r"|conversation\s+has\s+reached\s+\d+\s+model\s+turns",
            r"|当前会话模型已回复\s*\d+\s*轮",
            r#"|encrypted[\s_]+(?:(?:function|tool|reasoning|item)[\s_]+)*(?:output[\s_]+)?content[^"\n]{0,60}(?:could\s+not\s+be\s+(?:verified|decrypted|decoded)|(?:verification|decryption)\s+failed|error)"#,
            r"|\binvalid[\s_]+encrypted[\s_]+content\b",
        ))
        .case_insensitive(true)
        .size_limit(MAX_REGEX_COMPILED_BYTES)
        .dfa_size_limit(MAX_REGEX_COMPILED_BYTES)
        .build()
        .expect("valid provider_limit regex")
    });
    re.is_match(truncate_utf8(reason, MAX_MATCH_SAMPLE_BYTES)) || re.is_match(truncate_utf8(body, MAX_MATCH_SAMPLE_BYTES))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample_rules() -> Vec<ErrorRule> {
        vec![
            ErrorRule {
                id: 1,
                provider_id: Some(7),
                priority: DROP_LIST_PRIORITY,
                status_codes: "403".to_string(),
                body_regex: Some(escape_literal_regex("account suspended")),
                action: ErrorAction::InvalidKey,
                note: Some("account suspended".to_string()),
                enabled: true,
                origin: RuleOrigin::DropList,
                ..Default::default()
            },
            ErrorRule {
                id: 10,
                priority: 10,
                body_regex: Some("insufficient[_ ]?(quota|balance)|余额不足".to_string()),
                action: ErrorAction::Exhausted,
                enabled: true,
                ..Default::default()
            },
            ErrorRule { id: 60, priority: 60, status_codes: "429".to_string(), action: ErrorAction::RateLimited, cooldown_s: Some(60), enabled: true, ..Default::default() },
            ErrorRule { id: 80, priority: 80, status_codes: "400-499".to_string(), action: ErrorAction::ClientError, enabled: true, ..Default::default() },
        ]
    }
    #[test]
    fn classifies_embedded_200_exhausted_and_retry_after() {
        let rules = sample_rules();
        let c1 = classify(&rules, 1, 200, r#"{"error":{"message":"您的账户余额不足，请充值"}}"#, None);
        assert_eq!(c1.action, ErrorAction::Exhausted);
        assert_eq!(c1.rule_id, Some(10));
        let c2 = classify(&rules, 1, 429, r#"{"error":{"message":"slow down"}}"#, Some("120"));
        assert_eq!(c2.action, ErrorAction::RateLimited);
        assert_eq!(c2.cooldown_s, None);
        let c3 = classify(&rules, 7, 403, r#"{"error":{"message":"Account Suspended"}}"#, None);
        assert_eq!(c3.action, ErrorAction::InvalidKey);
        assert_eq!(c3.rule_id, Some(1));
        let c4 = classify(&rules, 1, 400, r#"{"error":{"message":"bad max_tokens"}}"#, None);
        assert_eq!(c4.action, ErrorAction::ClientError);
    }
    #[test]
    fn status_spec_validation_and_matching() {
        assert_eq!(validate_status_codes("403, 500-503", 400, 599).unwrap(), "403,500-503");
        assert!(validate_status_codes("503-500", 400, 599).is_err());
        assert!(validate_status_codes("200", 400, 599).is_err());
        assert!(status_matches("408,500-599", 529));
        assert!(!status_matches("408,500-599", 429));
    }
    #[test]
    fn detects_per_request_balance_shortfall_with_positive_balance_only() {
        for message in [
            "Insufficient balance (estimated ¥4.47, current ¥4.02); no fee was charged. Top up ¥20+",
            "Insufficient balance (estimated ¥2.83, current ¥2.66); no fee was charged.",
            "Insufficient balance (estimated ¥4.47, current ¥4.47); no fee was charged.",
            "Insufficient balance: required $1,250.50, available $1,000.00",
            "Insufficient balance: current balance $3.20, estimated cost $5.10",
            "余额不足（预计消耗 ¥4.47，当前余额 ¥4.02）",
        ] {
            assert!(is_per_request_balance_shortfall(message), "{message}");
        }
        // Depleted, overdue, negative or unrelated messages must still exhaust the key.
        for message in [
            "Insufficient balance (current ¥0.00); no fee was charged.",
            "Insufficient balance (estimated ¥4.47, current ¥0.00); no fee was charged.",
            "Insufficient balance (estimated ¥4.47, current -¥0.50); no fee was charged.",
            "Insufficient balance (estimated ¥4.47, current ¥-0.50); no fee was charged.",
            "Your balance is ¥0.04 overdue; no fee was charged.",
            "You exceeded your current quota, please check your plan and billing details.",
            "Insufficient balance (estimated ¥1.00, current ¥5.00)",
            "concurrent 5, estimated 10",
        ] {
            assert!(!is_per_request_balance_shortfall(message), "{message}");
        }
    }
    #[test]
    fn detects_provider_specific_client_rejections_without_matching_generic_4xx() {
        for (status, msg) in [
            (400, r#"model "gpt-6.3-astra" rejects images larger than 1048576 bytes (got 4091413 bytes)"#),
            (400, "image size exceeds the maximum limit of 1MB"),
            (400, r#"model "gpt-6.3-astra" does not support audio input"#),
            (400, "Responses 复合输入类型 input_audio 暂不支持可靠的请求前计费"),
            (400, "今天暂时不能发图片哦，换成文字描述再发一次就行～"),
            (400, "This conversation has reached 100 model turns. Run /compact to continue."),
            (400, "当前会话模型已回复 105 轮，达到上限。"),
            (400, "Upstream encrypted content error (details redacted)"),
            (400, "Encrypted function output content could not be decrypted or decoded."),
            (400, "The encrypted content for item rs_1 could not be verified."),
            (400, "invalid_encrypted_content"),
            (413, "Request payload is too large"),
            (426, "WebSocket upgrade required (Upgrade: websocket)"),
        ] {
            assert!(is_provider_specific_client_rejection(status, msg, msg), "{status}: {msg}");
        }
        for (status, msg) in [
            (400, "invalid temperature value"),
            (400, "bad max_tokens"),
            (400, "Missing required parameter: 'messages'"),
            (400, "This model's maximum context length is 128000 tokens"),
            (400, "Invalid image URL"),
            (400, "stream_options requires stream=true"),
            (400, r#"{"error":{"message":"Missing required field 'encrypted_content'","type":"invalid_request_error"}}"#),
            (404, "previous response not found"),
        ] {
            assert!(!is_provider_specific_client_rejection(status, msg, msg), "{status}: {msg}");
        }
    }
}
