use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

// JSON consumers may round nanodollar amounts above the safe integer range.
// Write strings and also accept numeric amounts in existing backups.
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

    pub fn serialize<S>(value: &i64, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&value.to_string())
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<i64, D::Error>
    where
        D: Deserializer<'de>,
    {
        I64Repr::deserialize(deserializer)?.into_amount()
    }
}

pub mod option_i64_as_string {
    use super::*;

    pub fn serialize<S>(value: &Option<i64>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match value {
            Some(value) => serializer.serialize_some(&value.to_string()),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<i64>, D::Error>
    where
        D: Deserializer<'de>,
    {
        Option::<I64Repr>::deserialize(deserializer)?
            .map(I64Repr::into_amount)
            .transpose()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WireFormat {
    #[serde(rename = "anthropic")]
    Anthropic,
    #[serde(rename = "openai-chat")]
    OpenAiChat,
    #[serde(rename = "openai-responses")]
    OpenAiResponses,
    #[serde(rename = "openai-image-generation")]
    OpenAiImageGeneration,
    #[serde(rename = "openai-image-edit")]
    OpenAiImageEdit,
}

impl WireFormat {
    pub const TEXT: &'static [WireFormat] = &[
        WireFormat::Anthropic,
        WireFormat::OpenAiChat,
        WireFormat::OpenAiResponses,
    ];

    pub const ALL: &'static [WireFormat] = &[
        WireFormat::Anthropic,
        WireFormat::OpenAiChat,
        WireFormat::OpenAiResponses,
        WireFormat::OpenAiImageGeneration,
        WireFormat::OpenAiImageEdit,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            WireFormat::Anthropic => "anthropic",
            WireFormat::OpenAiChat => "openai-chat",
            WireFormat::OpenAiResponses => "openai-responses",
            WireFormat::OpenAiImageGeneration => "openai-image-generation",
            WireFormat::OpenAiImageEdit => "openai-image-edit",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "anthropic" => Some(WireFormat::Anthropic),
            "openai-chat" => Some(WireFormat::OpenAiChat),
            "openai-responses" => Some(WireFormat::OpenAiResponses),
            "openai-image-generation" => Some(WireFormat::OpenAiImageGeneration),
            "openai-image-edit" => Some(WireFormat::OpenAiImageEdit),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorAction {
    Exhausted,
    InvalidKey,
    RateLimited,
    UpstreamError,
    ClientError,
}

impl ErrorAction {
    pub const ALL: &'static [ErrorAction] = &[
        ErrorAction::Exhausted,
        ErrorAction::InvalidKey,
        ErrorAction::RateLimited,
        ErrorAction::UpstreamError,
        ErrorAction::ClientError,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ErrorAction::Exhausted => "EXHAUSTED",
            ErrorAction::InvalidKey => "INVALID_KEY",
            ErrorAction::RateLimited => "RATE_LIMITED",
            ErrorAction::UpstreamError => "UPSTREAM_ERROR",
            ErrorAction::ClientError => "CLIENT_ERROR",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "EXHAUSTED" => Some(ErrorAction::Exhausted),
            "INVALID_KEY" => Some(ErrorAction::InvalidKey),
            "RATE_LIMITED" => Some(ErrorAction::RateLimited),
            "UPSTREAM_ERROR" => Some(ErrorAction::UpstreamError),
            "CLIENT_ERROR" => Some(ErrorAction::ClientError),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyStatus {
    Active,
    Exhausted,
    RateLimited,
    Invalid,
    Disabled,
}

impl KeyStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            KeyStatus::Active => "active",
            KeyStatus::Exhausted => "exhausted",
            KeyStatus::RateLimited => "rate_limited",
            KeyStatus::Invalid => "invalid",
            KeyStatus::Disabled => "disabled",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "exhausted" => KeyStatus::Exhausted,
            "rate_limited" => KeyStatus::RateLimited,
            "invalid" => KeyStatus::Invalid,
            "disabled" => KeyStatus::Disabled,
            _ => KeyStatus::Active,
        }
    }

    /// Dropped (`invalid`) or manually `disabled` keys are protected from automatic reactivation.
    pub fn is_protected(self) -> bool {
        matches!(self, KeyStatus::Invalid | KeyStatus::Disabled)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyStrategy {
    Sequential,
    RoundRobin,
    Weighted,
}

impl KeyStrategy {
    pub fn as_str(self) -> &'static str {
        match self {
            KeyStrategy::Sequential => "sequential",
            KeyStrategy::RoundRobin => "round_robin",
            KeyStrategy::Weighted => "weighted",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "sequential" => Some(KeyStrategy::Sequential),
            "round_robin" => Some(KeyStrategy::RoundRobin),
            "weighted" => Some(KeyStrategy::Weighted),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BalanceMode {
    Standard,
    Custom,
    None,
}

impl BalanceMode {
    pub fn as_str(self) -> &'static str {
        match self {
            BalanceMode::Standard => "standard",
            BalanceMode::Custom => "custom",
            BalanceMode::None => "none",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "standard" => Some(BalanceMode::Standard),
            "custom" => Some(BalanceMode::Custom),
            "none" => Some(BalanceMode::None),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecheckMode {
    Auto,
    Balance,
    Manual,
}

impl RecheckMode {
    pub fn as_str(self) -> &'static str {
        match self {
            RecheckMode::Auto => "auto",
            RecheckMode::Balance => "balance",
            RecheckMode::Manual => "manual",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "auto" => Some(RecheckMode::Auto),
            "balance" => Some(RecheckMode::Balance),
            "manual" => Some(RecheckMode::Manual),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProtocolMode {
    Passthrough,
    Translate,
}

impl ProtocolMode {
    pub fn as_str(self) -> &'static str {
        match self {
            ProtocolMode::Passthrough => "passthrough",
            ProtocolMode::Translate => "translate",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "passthrough" => Some(ProtocolMode::Passthrough),
            "translate" => Some(ProtocolMode::Translate),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleOrigin {
    Rule,
    DropList,
}

impl RuleOrigin {
    pub fn as_str(self) -> &'static str {
        match self {
            RuleOrigin::Rule => "rule",
            RuleOrigin::DropList => "drop_list",
        }
    }

    pub fn parse(s: &str) -> Self {
        if s == "drop_list" {
            RuleOrigin::DropList
        } else {
            RuleOrigin::Rule
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Provider {
    pub id: i64,
    pub name: String,
    pub provider_type: String,
    pub base_url: String,
    pub formats: Vec<WireFormat>,
    pub protocol_mode: ProtocolMode,
    pub key_strategy: KeyStrategy,
    pub model_map: BTreeMap<String, String>,
    pub models: Vec<String>,
    pub models_fetched_at: Option<i64>,
    pub model_allowlist: bool,
    pub balance_mode: BalanceMode,
    pub balance_path: Option<String>,
    pub balance_field: Option<String>,
    pub balance_divisor: f64,
    pub recheck_mode: RecheckMode,
    pub recheck_hours: f64,
    pub test_model: Option<String>,
    pub parse_usage: bool,
    pub supports_streaming: bool,
    pub timeout_ms: i64,
    pub stream_idle_timeout_ms: i64,
    pub max_concurrency: i64,
    pub cb_failure_threshold: i64,
    pub cb_cooldown_s: i64,
    pub extra_headers: BTreeMap<String, String>,
    pub enabled: bool,
    pub health_status: String,
    pub last_health_check_at: Option<i64>,
    pub last_health_error: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderKey {
    pub id: i64,
    pub provider_id: i64,
    pub alias: String,
    #[serde(skip_serializing)]
    pub key_enc: String,
    pub key_version: i64,
    pub key_hint: String,
    pub priority: i64,
    pub weight: i64,
    pub max_concurrency: Option<i64>,
    pub status: KeyStatus,
    pub status_reason: Option<String>,
    pub status_code: Option<i64>,
    pub status_changed_at: Option<i64>,
    pub cooldown_until: Option<i64>,
    pub next_recheck_at: Option<i64>,
    pub balance: Option<f64>,
    pub balance_checked_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyStatePatch {
    pub status: KeyStatus,
    pub status_reason: Option<String>,
    pub status_code: Option<i64>,
    pub cooldown_until: Option<i64>,
    pub next_recheck_at: Option<i64>,
}

impl KeyStatePatch {
    pub fn active() -> Self {
        Self {
            status: KeyStatus::Active,
            status_reason: None,
            status_code: None,
            cooldown_until: None,
            next_recheck_at: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Route {
    pub id: i64,
    pub name: String,
    pub model_patterns: Vec<String>,
    pub is_default: bool,
    pub position: i64,
    pub provider_ids: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorRule {
    pub id: i64,
    pub provider_id: Option<i64>,
    pub priority: i64,
    pub status_codes: String,
    pub body_regex: Option<String>,
    pub action: ErrorAction,
    pub cooldown_s: Option<i64>,
    pub note: Option<String>,
    pub enabled: bool,
    pub origin: RuleOrigin,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GatewayKey {
    pub id: i64,
    pub name: String,
    #[serde(skip_serializing)]
    pub key_hash: String,
    pub key_prefix: String,
    pub route_id: Option<i64>,
    #[serde(default)]
    pub model_map: BTreeMap<String, GatewayModelTarget>,
    pub rpm_limit: Option<i64>,
    pub max_concurrency: Option<i64>,
    #[serde(with = "option_i64_as_string")]
    pub spend_limit_nano_usd: Option<i64>,
    #[serde(with = "i64_as_string")]
    pub spend_total_nano_usd: i64,
    pub enabled: bool,
    pub disabled_reason: Option<String>,
    pub last_used_at: Option<i64>,
    pub created_at: i64,
}

/// A manual stop survives a cap edit. Unverified spend only applies while a
/// spend cap is active, and a cap stop is recomputed from the active limit.
pub fn gateway_key_disabled_reason(
    manual: bool,
    unknown_cost: bool,
    limit: Option<i64>,
    total: i64,
) -> Option<&'static str> {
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

#[derive(Debug, Clone, Copy)]
pub struct GatewayKeySpendUpdate {
    pub gateway_key_id: i64,
    pub spend_total_nano_usd: i64,
    pub disabled_reason: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GatewayModelTarget {
    pub provider_id: i64,
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub log_retention_days: i64,
    pub max_attempts: i64,
    pub balance_refresh_hours: f64,
    pub model_refresh_hours: f64,
    pub health_check_interval_s: i64,
    pub request_timeout_ms: i64,
    pub stream_idle_timeout_ms: i64,
    pub retry_budget_percent: i64,
    pub retry_base_backoff_ms: i64,
    pub keep_retrying_pending_requests: bool,
    pub config_version: i64,
}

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attempt {
    pub provider_id: i64,
    pub provider: String,
    pub key_id: i64,
    pub key: String,
    pub model: String,
    pub status: u16,
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestLogEntry {
    pub ts: i64,
    pub request_id: String,
    pub gateway_key_id: Option<i64>,
    #[serde(skip)]
    pub upstream_completed: bool,
    #[serde(skip)]
    pub unknown_upstream_cost: bool,
    pub route_id: Option<i64>,
    pub format: String,
    pub path: String,
    pub model: Option<String>,
    pub upstream_model: Option<String>,
    pub provider_id: Option<i64>,
    pub key_id: Option<i64>,
    pub status: u16,
    pub stream: bool,
    pub latency_ms: i64,
    pub gateway_overhead_ms: i64,
    pub upstream_ttfb_ms: Option<i64>,
    pub ttfb_ms: Option<i64>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub cache_tokens: Option<i64>,
    pub cache_write_tokens: Option<i64>,
    pub cost_nano_usd: Option<i64>,
    pub cost_reason: Option<String>,
    pub priced_model: Option<String>,
    pub price_match_type: Option<String>,
    pub price_tier_threshold_tokens: Option<i64>,
    pub cache_read_savings_nano_usd: Option<i64>,
    pub failovers: i64,
    pub attempts: Vec<Attempt>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestLogRow {
    pub id: i64,
    pub ts: i64,
    pub request_id: Option<String>,
    pub gateway_key_id: Option<i64>,
    pub route_id: Option<i64>,
    pub format: Option<String>,
    pub path: Option<String>,
    pub model: Option<String>,
    pub upstream_model: Option<String>,
    pub provider_id: Option<i64>,
    pub key_id: Option<i64>,
    pub status: Option<i64>,
    pub stream: bool,
    pub latency_ms: Option<i64>,
    pub gateway_overhead_ms: Option<i64>,
    pub upstream_ttfb_ms: Option<i64>,
    pub ttfb_ms: Option<i64>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub cache_tokens: Option<i64>,
    pub cache_write_tokens: Option<i64>,
    pub cost_nano_usd: Option<i64>,
    pub cost_reason: Option<String>,
    pub priced_model: Option<String>,
    pub price_match_type: Option<String>,
    pub price_tier_threshold_tokens: Option<i64>,
    pub cache_read_savings_nano_usd: Option<i64>,
    pub failovers: i64,
    pub attempts: Vec<Attempt>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminSession {
    pub token_hash: String,
    pub csrf_token: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub last_seen_at: i64,
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditLogRow {
    pub id: i64,
    pub ts: i64,
    pub actor: String,
    pub ip_address: Option<String>,
    pub action: String,
    pub target_type: Option<String>,
    pub target_id: Option<String>,
    pub summary: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveEvent {
    pub kind: String,
    pub ts: i64,
    pub payload: serde_json::Value,
}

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
        let encoded = serde_json::to_value(NanoDollars {
            total: max,
            cap: Some(max - 1),
        })
        .unwrap();
        assert_eq!(encoded["total"], max.to_string());
        assert_eq!(encoded["cap"], (max - 1).to_string());

        let decoded: NanoDollars = serde_json::from_value(serde_json::json!({
            "total": max,
            "cap": max - 1
        }))
        .unwrap();
        assert_eq!(decoded.total, max);
        assert_eq!(decoded.cap, Some(max - 1));
    }
}
