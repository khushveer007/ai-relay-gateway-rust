use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
// JSON consumers may round nanodollar amounts above the safe integer range. Write strings and also accept numeric amounts in existing backups.
#[derive(Deserialize)]
#[serde(untagged)]
enum I64Repr {
    String(String),
    Number(i64),
}
impl I64Repr {
    fn into_amount<E: serde::de::Error>(self) -> Result<i64, E> {
        match self {
            Self::String(value) => value.parse().map_err(E::custom),
            Self::Number(value) => Ok(value),
        }
    }
}

pub mod i64_as_string {
    use super::*;
    pub fn serialize<S: Serializer>(value: &i64, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&value.to_string())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i64, D::Error> {
        I64Repr::deserialize(deserializer)?.into_amount()
    }
}

pub mod option_i64_as_string {
    use super::*;
    pub fn serialize<S: Serializer>(value: &Option<i64>, serializer: S) -> Result<S::Ok, S::Error> {
        value.map(|n| n.to_string()).serialize(serializer)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<i64>, D::Error> {
        Option::<I64Repr>::deserialize(deserializer)?.map(I64Repr::into_amount).transpose()
    }
}
string_enum!(WireFormat {
    Anthropic => "anthropic",
    OpenAiChat => "openai-chat",
    OpenAiResponses => "openai-responses",
    OpenAiImageGeneration => "openai-image-generation",
    OpenAiImageEdit => "openai-image-edit",
});
impl WireFormat {
    pub const TEXT: &'static [Self] = &[Self::Anthropic, Self::OpenAiChat, Self::OpenAiResponses];
}
string_enum!(ErrorAction {
    Exhausted => "EXHAUSTED",
    InvalidKey => "INVALID_KEY",
    RateLimited => "RATE_LIMITED",
    UpstreamError => "UPSTREAM_ERROR",
    ClientError => "CLIENT_ERROR",
});
string_enum!(KeyStatus {
    Active => "active",
    Exhausted => "exhausted",
    RateLimited => "rate_limited",
    Invalid => "invalid",
    Disabled => "disabled",
} default Active);
impl KeyStatus {
    /// Dropped or manually disabled keys are protected from automatic reactivation.
    pub fn is_protected(self) -> bool {
        matches!(self, Self::Invalid | Self::Disabled)
    }
}
string_enum!(KeyStrategy { Sequential => "sequential", RoundRobin => "round_robin", Weighted => "weighted" });
string_enum!(BalanceMode { Standard => "standard", Custom => "custom", None => "none" });
string_enum!(RecheckMode { Auto => "auto", Balance => "balance", Manual => "manual" });
string_enum!(ProtocolMode { Passthrough => "passthrough", Translate => "translate" });
string_enum!(RuleOrigin { Rule => "rule", DropList => "drop_list" } default Rule);
// Defaults mirror the enum fallbacks used when reading persisted configuration.
macro_rules! enum_defaults {
    ($($name:ident => $variant:ident),+ $(,)?) => {
        $(impl Default for $name { fn default() -> Self { Self::$variant } })+
    };
}
enum_defaults! {
    ProtocolMode => Passthrough, KeyStrategy => Sequential, BalanceMode => Standard, RecheckMode => Auto,
    KeyStatus => Active, RuleOrigin => Rule, ErrorAction => UpstreamError,
}
record! { Provider [Default] {
    id: i64, name: String, provider_type: String, base_url: String, formats: Vec<WireFormat>, protocol_mode: ProtocolMode,
    key_strategy: KeyStrategy, model_map: BTreeMap<String, String>, models: Vec<String>, models_fetched_at: Option<i64>,
    model_allowlist: bool, balance_mode: BalanceMode, balance_path: Option<String>, balance_field: Option<String>,
    balance_divisor: f64, recheck_mode: RecheckMode, recheck_hours: f64, test_model: Option<String>, parse_usage: bool,
    supports_streaming: bool, timeout_ms: i64, stream_idle_timeout_ms: i64, max_concurrency: i64, cb_failure_threshold: i64,
    cb_cooldown_s: i64, extra_headers: BTreeMap<String, String>, enabled: bool, health_status: String,
    last_health_check_at: Option<i64>, last_health_error: Option<String>, created_at: i64,
}}
record! { ProviderKey [Default] {
    id: i64, provider_id: i64, alias: String, #[serde(skip_serializing)] key_enc: String, key_version: i64,
    key_hint: String, priority: i64, weight: i64, max_concurrency: Option<i64>, status: KeyStatus,
    status_reason: Option<String>, status_code: Option<i64>, status_changed_at: Option<i64>, cooldown_until: Option<i64>,
    next_recheck_at: Option<i64>, balance: Option<f64>, balance_checked_at: Option<i64>, created_at: i64,
}}
record! { KeyStatePatch {
    status: KeyStatus, status_reason: Option<String>, status_code: Option<i64>, cooldown_until: Option<i64>,
    next_recheck_at: Option<i64>,
}}
impl KeyStatePatch {
    pub fn active() -> Self {
        Self { status: KeyStatus::Active, status_reason: None, status_code: None, cooldown_until: None, next_recheck_at: None }
    }
}
record! { Route [Default] {
    id: i64, name: String, model_patterns: Vec<String>, is_default: bool, position: i64, provider_ids: Vec<i64>,
}}
record! { ErrorRule [Default] {
    id: i64, provider_id: Option<i64>, priority: i64, status_codes: String, body_regex: Option<String>, action: ErrorAction,
    cooldown_s: Option<i64>, note: Option<String>, enabled: bool, origin: RuleOrigin,
}}
record! { GatewayKey [Default] {
    id: i64, name: String, #[serde(skip_serializing)] key_hash: String, key_prefix: String, route_id: Option<i64>,
    #[serde(default)] model_map: BTreeMap<String, GatewayModelTarget>, rpm_limit: Option<i64>, max_concurrency: Option<i64>,
    #[serde(with = "option_i64_as_string")] spend_limit_nano_usd: Option<i64>,
    #[serde(with = "i64_as_string")] spend_total_nano_usd: i64, enabled: bool, disabled_reason: Option<String>,
    last_used_at: Option<i64>, created_at: i64,
}}
/// A manual stop survives a cap edit. Unverified spend only applies while a spend cap is active, and a cap stop is recomputed from the active limit.
pub fn gateway_key_disabled_reason(manual: bool, unknown_cost: bool, limit: Option<i64>, total: i64) -> Option<&'static str> {
    if manual {
        Some("manual")
    } else if limit.is_some() && unknown_cost {
        Some("unknown_cost")
    } else if limit.is_some_and(|cap| total >= cap) {
        Some("spend_limit")
    } else {
        None
    }
}
fields! { #[derive(Debug, Clone, Copy)] GatewayKeySpendUpdate { gateway_key_id: i64, spend_total_nano_usd: i64, disabled_reason: Option<&'static str>, }}
record! { GatewayModelTarget { provider_id: i64, model: String, }}
record! { Settings {
    log_retention_days: i64, max_attempts: i64, balance_refresh_hours: f64, model_refresh_hours: f64,
    health_check_interval_s: i64, request_timeout_ms: i64, stream_idle_timeout_ms: i64, retry_budget_percent: i64,
    retry_base_backoff_ms: i64, keep_retrying_pending_requests: bool, config_version: i64,
}}
impl Default for Settings {
    fn default() -> Self {
        Self {
            log_retention_days: 14,
            max_attempts: 10,
            balance_refresh_hours: 6.0,
            model_refresh_hours: 12.0,
            health_check_interval_s: 300,
            request_timeout_ms: 180_000,
            stream_idle_timeout_ms: 90_000,
            retry_budget_percent: 0,
            retry_base_backoff_ms: 200,
            keep_retrying_pending_requests: false,
            config_version: 1,
        }
    }
}
record! { Attempt {
    provider_id: i64, provider: String, key_id: i64, key: String, model: String, status: u16, action: String,
    #[serde(skip_serializing_if = "Option::is_none")] reason: Option<String>, ms: u64,
}}
record! { RequestLogEntry [Default] {
    ts: i64, request_id: String, gateway_key_id: Option<i64>, #[serde(skip)] upstream_completed: bool,
    #[serde(skip)] unknown_upstream_cost: bool, route_id: Option<i64>, format: String, path: String, model: Option<String>,
    upstream_model: Option<String>, provider_id: Option<i64>, key_id: Option<i64>, status: u16, stream: bool,
    latency_ms: i64, gateway_overhead_ms: i64, upstream_ttfb_ms: Option<i64>, ttfb_ms: Option<i64>,
    input_tokens: Option<i64>, output_tokens: Option<i64>, cache_tokens: Option<i64>, cache_write_tokens: Option<i64>,
    cost_nano_usd: Option<i64>, cost_reason: Option<String>, priced_model: Option<String>, price_match_type: Option<String>,
    price_tier_threshold_tokens: Option<i64>, cache_read_savings_nano_usd: Option<i64>, failovers: i64,
    attempts: Vec<Attempt>, error: Option<String>,
}}
record! { RequestLogRow {
    id: i64, ts: i64, request_id: Option<String>, gateway_key_id: Option<i64>, route_id: Option<i64>,
    format: Option<String>, path: Option<String>, model: Option<String>, upstream_model: Option<String>,
    provider_id: Option<i64>, key_id: Option<i64>, status: Option<i64>, stream: bool, latency_ms: Option<i64>,
    gateway_overhead_ms: Option<i64>, upstream_ttfb_ms: Option<i64>, ttfb_ms: Option<i64>, input_tokens: Option<i64>,
    output_tokens: Option<i64>, cache_tokens: Option<i64>, cache_write_tokens: Option<i64>, cost_nano_usd: Option<i64>,
    cost_reason: Option<String>, priced_model: Option<String>, price_match_type: Option<String>,
    price_tier_threshold_tokens: Option<i64>, cache_read_savings_nano_usd: Option<i64>, failovers: i64,
    attempts: Vec<Attempt>, error: Option<String>,
}}
record! { AdminSession [sqlx::FromRow] {
    token_hash: String, csrf_token: String, created_at: i64, expires_at: i64, last_seen_at: i64, ip_address: Option<String>,
    user_agent: Option<String>,
}}
record! { AuditLogRow [sqlx::FromRow] {
    id: i64, ts: i64, actor: String, ip_address: Option<String>, action: String, target_type: Option<String>,
    target_id: Option<String>, summary: String, status: String,
}}
record! { LiveEvent { kind: String, ts: i64, payload: serde_json::Value, }}
pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[cfg(test)]
mod serde_tests {
    use serde::{Deserialize, Serialize};
    #[derive(Debug, Deserialize, Serialize)]
    struct NanoDollars {
        #[serde(with = "super::i64_as_string")]
        total: i64,
        #[serde(with = "super::option_i64_as_string")]
        cap: Option<i64>,
    }
    #[test]
    fn nanodollar_values_serialize_exactly_and_accept_older_numbers() {
        let max = i64::MAX;
        let encoded = serde_json::to_value(NanoDollars { total: max, cap: Some(max - 1) }).unwrap();
        assert_eq!(encoded["total"], max.to_string());
        assert_eq!(encoded["cap"], (max - 1).to_string());
        let decoded: NanoDollars = serde_json::from_value(serde_json::json!({"total": max, "cap": max - 1})).unwrap();
        assert_eq!(decoded.total, max);
        assert_eq!(decoded.cap, Some(max - 1));
    }
}
