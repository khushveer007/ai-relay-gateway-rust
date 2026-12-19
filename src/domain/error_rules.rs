use std::sync::OnceLock;

use dashmap::DashMap;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::db::models::{ErrorAction, ErrorRule, RuleOrigin};

/// Priority for per-provider drop-list rules so they evaluate before normal rules (priority >= 0).
pub const DROP_LIST_PRIORITY: i64 = -1;
const MAX_REGEX_COMPILED_BYTES: usize = 256 * 1024;
const MAX_MATCH_SAMPLE_BYTES: usize = 16_384;
const REGEX_CACHE_LIMIT: usize = 512;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Classification {
    pub action: ErrorAction,
    pub rule_id: Option<i64>,
    pub cooldown_s: Option<i64>,
    pub reason: String,
}

fn regex_cache() -> &'static DashMap<String, Option<Regex>> {
    static CACHE: OnceLock<DashMap<String, Option<Regex>>> = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

/// Compile a case-insensitive linear-time Rust regex (mathematically immune to ReDoS).
pub fn compile_rule_regex(src: &str) -> Result<Regex, String> {
    RegexBuilder::new(src)
        .case_insensitive(true)
        .size_limit(MAX_REGEX_COMPILED_BYTES)
        .dfa_size_limit(MAX_REGEX_COMPILED_BYTES)
        .build()
        .map_err(|e| e.to_string())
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
    let mut parts = Vec::new();
    for raw in input.split(|c: char| c == ',' || c.is_whitespace()) {
        let t = raw.trim();
        if !t.is_empty() {
            parts.push(t);
        }
    }
    parts.join(",")
}

/// Validate status codes string (e.g. "402", "401,403", "500-599").
pub fn validate_status_codes(input: &str, min_code: u16, max_code: u16) -> Result<String, String> {
    let norm = normalize_status_codes(input);
    if norm.is_empty() {
        return Ok(String::new());
    }
    for token in norm.split(',') {
        if let Some((lo_s, hi_s)) = token.split_once('-') {
            if lo_s.len() != 3 || hi_s.len() != 3 {
                return Err("Enter codes like 403, 418 or 500-503.".to_string());
            }
            let lo: u16 = lo_s
                .parse()
                .map_err(|_| "Enter codes like 403, 418 or 500-503.".to_string())?;
            let hi: u16 = hi_s
                .parse()
                .map_err(|_| "Enter codes like 403, 418 or 500-503.".to_string())?;
            if lo > hi {
                return Err("A range must go up, like 500-503.".to_string());
            }
            if lo < min_code || hi > max_code {
                return Err(format!("Use error codes from {min_code} to {max_code}."));
            }
        } else {
            if token.len() != 3 {
                return Err("Enter codes like 403, 418 or 500-503.".to_string());
            }
            let code: u16 = token
                .parse()
                .map_err(|_| "Enter codes like 403, 418 or 500-503.".to_string())?;
            if code < min_code || code > max_code {
                return Err(format!("Use error codes from {min_code} to {max_code}."));
            }
        }
    }
    Ok(norm)
}

/// Match an HTTP status against a spec like "402", "401,403", "500-599", or "" (any).
pub fn status_matches(spec: &str, status: u16) -> bool {
    let s = spec.trim();
    if s.is_empty() || s == "*" {
        return true;
    }
    for part in s.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        if let Some((lo_s, hi_s)) = p.split_once('-') {
            if let (Ok(lo), Ok(hi)) = (lo_s.trim().parse::<u16>(), hi_s.trim().parse::<u16>()) {
                if status >= lo && status <= hi {
                    return true;
                }
            }
        } else if let Ok(code) = p.parse::<u16>() {
            if code == status {
                return true;
            }
        }
    }
    false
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
    let candidate = if trimmed.starts_with('{') {
        trimmed
    } else {
        trimmed
            .lines()
            .find_map(|l| l.strip_prefix("data:").map(str::trim))
            .unwrap_or(trimmed)
    };

    if let Ok(val) = serde_json::from_str::<serde_json::Value>(candidate) {
        let msg = val
            .pointer("/error/message")
            .and_then(|v| v.as_str())
            .or_else(|| val.get("message").and_then(|v| v.as_str()))
            .or_else(|| val.pointer("/error/msg").and_then(|v| v.as_str()))
            .or_else(|| val.get("msg").and_then(|v| v.as_str()))
            .or_else(|| val.get("error").and_then(|v| v.as_str()))
            .or_else(|| val.get("detail").and_then(|v| v.as_str()));
        if let Some(m) = msg {
            if !m.is_empty() {
                return (m.to_string(), m.to_string());
            }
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
pub fn classify(
    rules: &[ErrorRule],
    provider_id: i64,
    status: u16,
    body: &str,
    _retry_after: Option<&str>,
) -> Classification {
    if status == 0 {
        let reason = if body.trim().is_empty() {
            "network error".to_string()
        } else {
            body.chars().take(300).collect()
        };
        return Classification {
            action: ErrorAction::UpstreamError,
            rule_id: None,
            cooldown_s: None,
            reason,
        };
    }

    let (message, raw_reason) = read_error_text(body);
    let reason: String = if raw_reason.is_empty() {
        "empty response body".to_string()
    } else {
        raw_reason.chars().take(300).collect()
    };

    let sample = truncate_utf8(body, MAX_MATCH_SAMPLE_BYTES);
    let message_sample = truncate_utf8(&message, MAX_MATCH_SAMPLE_BYTES);

    // `rules` are pre-sorted: provider-specific first, then global; each ordered by priority, id.
    for rule in rules {
        if !rule.enabled {
            continue;
        }
        if let Some(pid) = rule.provider_id {
            if pid != provider_id {
                continue;
            }
        }
        // Rules with a status filter only match real HTTP error statuses, not 2xx embedded errors.
        if !rule.status_codes.trim().is_empty()
            && (status < 300 || !status_matches(&rule.status_codes, status))
        {
            continue;
        }
        if let Some(ref pattern) = rule.body_regex {
            if !pattern.is_empty() {
                let Some(re) = get_cached_regex(pattern) else {
                    continue;
                };
                let target = if rule.origin == RuleOrigin::DropList {
                    message_sample
                } else {
                    sample
                };
                if !re.is_match(target) {
                    continue;
                }
            }
        }
        return Classification {
            action: rule.action,
            rule_id: Some(rule.id),
            cooldown_s: None,
            reason,
        };
    }

    // Default fallbacks
    if status == 429 {
        return Classification {
            action: ErrorAction::RateLimited,
            rule_id: None,
            cooldown_s: None,
            reason,
        };
    }
    if (400..500).contains(&status) {
        return Classification {
            action: ErrorAction::ClientError,
            rule_id: None,
            cooldown_s: None,
            reason,
        };
    }
    Classification {
        action: ErrorAction::UpstreamError,
        rule_id: None,
        cooldown_s: None,
        reason,
    }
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
/// the key still holds positive funds and remains usable for smaller requests or once concurrent
/// in-flight pre-holds settle.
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
        let negative = caps.name(s1).is_some_and(|m| m.as_str() == "-")
            || caps.name(s2).is_some_and(|m| m.as_str() == "-");
        let raw = caps.name(n)?.as_str();
        let val: f64 = if raw.contains(',') {
            raw.replace(',', "").parse().ok()?
        } else {
            raw.parse().ok()?
        };
        if !val.is_finite() {
            return None;
        }
        Some(if negative { -val } else { val })
    };

    for re in [est_then_cur, cur_then_est] {
        for caps in re.captures_iter(sample) {
            if let (Some(estimated), Some(current)) = (
                parse_amount(&caps, "es1", "es2", "en"),
                parse_amount(&caps, "cs1", "cs2", "cn"),
            ) {
                if current > 0.0 && estimated >= current {
                    return true;
                }
            }
        }
    }
    false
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
                cooldown_s: None,
                note: Some("account suspended".to_string()),
                enabled: true,
                origin: RuleOrigin::DropList,
            },
            ErrorRule {
                id: 10,
                provider_id: None,
                priority: 10,
                status_codes: String::new(),
                body_regex: Some("insufficient[_ ]?(quota|balance)|余额不足".to_string()),
                action: ErrorAction::Exhausted,
                cooldown_s: None,
                note: None,
                enabled: true,
                origin: RuleOrigin::Rule,
            },
            ErrorRule {
                id: 60,
                provider_id: None,
                priority: 60,
                status_codes: "429".to_string(),
                body_regex: None,
                action: ErrorAction::RateLimited,
                cooldown_s: Some(60),
                note: None,
                enabled: true,
                origin: RuleOrigin::Rule,
            },
            ErrorRule {
                id: 80,
                provider_id: None,
                priority: 80,
                status_codes: "400-499".to_string(),
                body_regex: None,
                action: ErrorAction::ClientError,
                cooldown_s: None,
                note: None,
                enabled: true,
                origin: RuleOrigin::Rule,
            },
        ]
    }

    #[test]
    fn classifies_embedded_200_exhausted_and_retry_after() {
        let rules = sample_rules();
        let c1 = classify(
            &rules,
            1,
            200,
            r#"{"error":{"message":"您的账户余额不足，请充值"}}"#,
            None,
        );
        assert_eq!(c1.action, ErrorAction::Exhausted);
        assert_eq!(c1.rule_id, Some(10));

        let c2 = classify(
            &rules,
            1,
            429,
            r#"{"error":{"message":"slow down"}}"#,
            Some("120"),
        );
        assert_eq!(c2.action, ErrorAction::RateLimited);
        assert_eq!(c2.cooldown_s, None);

        let c3 = classify(
            &rules,
            7,
            403,
            r#"{"error":{"message":"Account Suspended"}}"#,
            None,
        );
        assert_eq!(c3.action, ErrorAction::InvalidKey);
        assert_eq!(c3.rule_id, Some(1));

        let c4 = classify(
            &rules,
            1,
            400,
            r#"{"error":{"message":"bad max_tokens"}}"#,
            None,
        );
        assert_eq!(c4.action, ErrorAction::ClientError);
    }

    #[test]
    fn status_spec_validation_and_matching() {
        assert_eq!(
            validate_status_codes("403, 500-503", 400, 599).unwrap(),
            "403,500-503"
        );
        assert!(validate_status_codes("503-500", 400, 599).is_err());
        assert!(validate_status_codes("200", 400, 599).is_err());
        assert!(status_matches("408,500-599", 529));
        assert!(!status_matches("408,500-599", 429));
    }

    #[test]
    fn detects_per_request_balance_shortfall_with_positive_balance_only() {
        assert!(is_per_request_balance_shortfall(
            "Insufficient balance (estimated ¥4.47, current ¥4.02); no fee was charged. Top up ¥20+"
        ));
        assert!(is_per_request_balance_shortfall(
            "Insufficient balance (estimated ¥2.83, current ¥2.66); no fee was charged."
        ));
        assert!(is_per_request_balance_shortfall(
            "Insufficient balance (estimated ¥4.47, current ¥4.47); no fee was charged."
        ));
        assert!(is_per_request_balance_shortfall(
            "Insufficient balance: required $1,250.50, available $1,000.00"
        ));
        assert!(is_per_request_balance_shortfall(
            "Insufficient balance: current balance $3.20, estimated cost $5.10"
        ));
        assert!(is_per_request_balance_shortfall(
            "余额不足（预计消耗 ¥4.47，当前余额 ¥4.02）"
        ));

        // Genuinely depleted / overdue / negative / unrelated messages must still exhaust the key.
        assert!(!is_per_request_balance_shortfall(
            "Insufficient balance (current ¥0.00); no fee was charged."
        ));
        assert!(!is_per_request_balance_shortfall(
            "Insufficient balance (estimated ¥4.47, current ¥0.00); no fee was charged."
        ));
        assert!(!is_per_request_balance_shortfall(
            "Insufficient balance (estimated ¥4.47, current -¥0.50); no fee was charged."
        ));
        assert!(!is_per_request_balance_shortfall(
            "Insufficient balance (estimated ¥4.47, current ¥-0.50); no fee was charged."
        ));
        assert!(!is_per_request_balance_shortfall(
            "Your balance is ¥0.04 overdue; no fee was charged."
        ));
        assert!(!is_per_request_balance_shortfall(
            "You exceeded your current quota, please check your plan and billing details."
        ));
        assert!(!is_per_request_balance_shortfall(
            "Insufficient balance (estimated ¥1.00, current ¥5.00)"
        ));
        assert!(!is_per_request_balance_shortfall(
            "concurrent 5, estimated 10"
        ));
    }
}
