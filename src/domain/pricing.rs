use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX_RATE_PICO: i64 = 1_000_000_000;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateFields {
    #[serde(default)]
    pub input: Option<i64>,
    #[serde(default)]
    pub output: Option<i64>,
    #[serde(default)]
    pub cache_read: Option<i64>,
    #[serde(default)]
    pub cache_write: Option<i64>,
}

impl RateFields {
    pub fn has_any(&self) -> bool {
        self.input.is_some()
            || self.output.is_some()
            || self.cache_read.is_some()
            || self.cache_write.is_some()
    }

    pub fn merge(catalog: &RateFields, overrides: &RateFields) -> RateFields {
        RateFields {
            input: overrides.input.or(catalog.input),
            output: overrides.output.or(catalog.output),
            cache_read: overrides.cache_read.or(catalog.cache_read),
            cache_write: overrides.cache_write.or(catalog.cache_write),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TierState {
    #[default]
    Base,
    Supported,
    Unsupported,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PriceTier {
    #[serde(default)]
    pub state: TierState,
    #[serde(default)]
    pub threshold_tokens: Option<i64>,
    #[serde(default)]
    pub rates: RateFields,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceRecord {
    pub model: String,
    #[serde(default)]
    pub catalog_imported: bool,
    #[serde(default)]
    pub catalog_base: RateFields,
    #[serde(default)]
    pub override_base: RateFields,
    #[serde(default)]
    pub catalog_tier: PriceTier,
    #[serde(default)]
    pub override_tier: RateFields,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceAlias {
    pub upstream_model: String,
    pub priced_model: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchType {
    Pinned,
    Exact,
    Normalized,
    Ambiguous,
    None,
}

impl MatchType {
    pub fn as_str(self) -> &'static str {
        match self {
            MatchType::Pinned => "pinned",
            MatchType::Exact => "exact",
            MatchType::Normalized => "normalized",
            MatchType::Ambiguous => "ambiguous",
            MatchType::None => "none",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceResolution {
    pub priced_model: Option<String>,
    pub match_type: MatchType,
    pub candidates: Vec<String>,
}

impl PriceResolution {
    pub fn unmatched() -> Self {
        Self {
            priced_model: None,
            match_type: MatchType::None,
            candidates: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct EffectivePrice {
    pub model: String,
    pub catalog_imported: bool,
    pub base: RateFields,
    pub tier: PriceTier,
}

#[derive(Debug, Clone, Default)]
pub struct PriceIndex {
    pub exact: HashMap<String, EffectivePrice>,
    pub pins: HashMap<String, String>,
    pub families: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Default)]
pub struct TokenUsage {
    pub input: Option<i64>,
    pub output: Option<i64>,
    pub cache: Option<i64>,
    pub cache_write: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct CapturedPrice {
    pub cost_nano_usd: Option<i64>,
    pub cost_reason: Option<String>,
    pub priced_model: Option<String>,
    pub price_match_type: MatchType,
    pub price_tier_threshold_tokens: Option<i64>,
    pub cache_read_savings_nano_usd: Option<i64>,
}

fn provider_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?:(?:anthropic|openai|azure|azure_ai|vertex_ai|vertex_ai_beta|gemini|google|bedrock|openrouter|deepseek|xai|mistral|cohere|groq|together_ai|fireworks_ai|perplexity|meta|amazon|moonshot|qwen|alibaba|huggingface)/)+")
            .expect("valid prefix regex")
    })
}

fn dated_suffix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"-(?:[0-9]{8}|[0-9]{4}-[0-9]{2}-[0-9]{2})(-thinking)?$")
            .expect("valid dated suffix regex")
    })
}

fn dot_version_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"([0-9])\.([0-9])").expect("valid version regex"))
}

pub fn valid_model_name(model: &str) -> bool {
    if model.is_empty() || model.len() > 512 || model.trim() != model {
        return false;
    }
    !model.chars().any(|c| c.is_control())
}

pub fn model_price_candidates(model: &str) -> Vec<String> {
    let unprefixed = provider_prefix_re().replace(model, "").into_owned();
    let undated = dated_suffix_re()
        .replace(&unprefixed, |caps: &regex::Captures| {
            caps.get(1).map(|m| m.as_str()).unwrap_or("").to_string()
        })
        .into_owned();
    let standard = undated
        .strip_suffix("-thinking")
        .unwrap_or(&undated)
        .to_string();
    let family = dot_version_re()
        .replace_all(&standard, "$1-$2")
        .into_owned();

    let mut out = Vec::with_capacity(5);
    for cand in [model.to_string(), unprefixed, undated, standard, family] {
        if !out.contains(&cand) {
            out.push(cand);
        }
    }
    out
}

pub fn build_price_index(prices: &[PriceRecord], aliases: &[PriceAlias]) -> PriceIndex {
    let mut exact = HashMap::new();
    let mut families: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for row in prices {
        let base = RateFields::merge(&row.catalog_base, &row.override_base);
        if valid_model_name(&row.model) && base.has_any() {
            let tier_rates = if row.catalog_tier.state == TierState::Supported {
                RateFields::merge(&row.catalog_tier.rates, &row.override_tier)
            } else {
                row.catalog_tier.rates.clone()
            };
            exact.insert(
                row.model.clone(),
                EffectivePrice {
                    model: row.model.clone(),
                    catalog_imported: row.catalog_imported,
                    base,
                    tier: PriceTier {
                        state: row.catalog_tier.state,
                        threshold_tokens: row.catalog_tier.threshold_tokens,
                        rates: tier_rates,
                    },
                },
            );
        }
    }

    for name in exact.keys() {
        if let Some(family) = model_price_candidates(name).pop() {
            families.entry(family).or_default().push(name.clone());
        }
    }
    for group in families.values_mut() {
        group.sort();
    }

    let mut pins = HashMap::new();
    for alias in aliases {
        if valid_model_name(&alias.upstream_model) {
            if let Some(ep) = exact.get(&alias.priced_model) {
                if ep.catalog_imported {
                    pins.insert(alias.upstream_model.clone(), alias.priced_model.clone());
                }
            }
        }
    }

    PriceIndex {
        exact,
        pins,
        families,
    }
}

pub fn resolve_price(index: &PriceIndex, model: Option<&str>) -> PriceResolution {
    let Some(model) = model else {
        return PriceResolution::unmatched();
    };
    if let Some(pinned) = index.pins.get(model) {
        return PriceResolution {
            priced_model: Some(pinned.clone()),
            match_type: MatchType::Pinned,
            candidates: Vec::new(),
        };
    }
    if index.exact.contains_key(model) {
        return PriceResolution {
            priced_model: Some(model.to_string()),
            match_type: MatchType::Exact,
            candidates: Vec::new(),
        };
    }
    if !valid_model_name(model) {
        return PriceResolution::unmatched();
    }

    let candidates = model_price_candidates(model);
    let direct = candidates.iter().find(|c| index.exact.contains_key(*c));
    let family_key = candidates.last().map(|s| s.as_str()).unwrap_or(model);
    let family = index.families.get(family_key);

    if let Some(d) = direct {
        PriceResolution {
            priced_model: Some(d.clone()),
            match_type: MatchType::Normalized,
            candidates: Vec::new(),
        }
    } else if let Some(group) = family {
        if group.len() == 1 {
            PriceResolution {
                priced_model: Some(group[0].clone()),
                match_type: MatchType::Normalized,
                candidates: Vec::new(),
            }
        } else if group.len() > 1 {
            PriceResolution {
                priced_model: None,
                match_type: MatchType::Ambiguous,
                candidates: group.clone(),
            }
        } else {
            PriceResolution::unmatched()
        }
    } else {
        PriceResolution::unmatched()
    }
}

fn round_nano(pico: i128) -> Option<i64> {
    let abs = pico.unsigned_abs();
    let nano = (abs + 500) / 1000;
    if nano > i64::MAX as u128 {
        return None;
    }
    let val = nano as i64;
    Some(if pico < 0 { -val } else { val })
}

pub fn price_usage(
    index: &PriceIndex,
    resolution: &PriceResolution,
    format: &str,
    usage: &TokenUsage,
) -> CapturedPrice {
    let mut result = CapturedPrice {
        cost_nano_usd: None,
        cost_reason: Some("no_usage".to_string()),
        priced_model: resolution.priced_model.clone(),
        price_match_type: resolution.match_type,
        price_tier_threshold_tokens: None,
        cache_read_savings_nano_usd: None,
    };

    if usage.input.is_none()
        && usage.output.is_none()
        && usage.cache.is_none()
        && usage.cache_write.is_none()
    {
        return result;
    }

    result.cost_reason = Some("unpriced".to_string());
    let Some(priced_model) = &resolution.priced_model else {
        return result;
    };
    let Some(price) = index.exact.get(priced_model) else {
        return result;
    };

    if [usage.input, usage.output, usage.cache, usage.cache_write]
        .iter()
        .any(|v| matches!(v, Some(n) if *n < 0))
    {
        return result;
    }

    let input = usage.input.unwrap_or(0) as i128;
    let output = usage.output.unwrap_or(0) as i128;
    let read = usage.cache.unwrap_or(0) as i128;
    let write = usage.cache_write.unwrap_or(0) as i128;

    let anthropic = format == "anthropic";
    let ordinary = if anthropic {
        input
    } else if input > read + write {
        input - read - write
    } else {
        0
    };

    let mut rates = &price.base;
    if price.tier.state != TierState::Base && (input + output + read + write) > 0 {
        let Some(threshold) = price.tier.threshold_tokens else {
            return result;
        };
        let basis = if anthropic || usage.input.is_none() {
            input + read + write
        } else {
            input
        };
        let above = basis > threshold as i128;
        if usage.input.is_none() && !above {
            return result;
        }
        if above {
            if price.tier.state != TierState::Supported {
                return result;
            }
            result.price_tier_threshold_tokens = Some(threshold);
            rates = &price.tier.rates;
        }
    }

    if read > 0 {
        if let (Some(inp_r), Some(cr_r)) = (rates.input, rates.cache_read) {
            result.cache_read_savings_nano_usd = round_nano((inp_r as i128 - cr_r as i128) * read);
        }
    }

    let pairs = [
        (ordinary, rates.input),
        (output, rates.output),
        (read, rates.cache_read),
        (write, rates.cache_write),
    ];

    let mut total: i128 = 0;
    for (count, rate) in pairs {
        if count == 0 {
            continue;
        }
        let Some(r) = rate else {
            return result;
        };
        total = total.saturating_add((r as i128) * count);
    }

    if let Some(cost) = round_nano(total) {
        result.cost_nano_usd = Some(cost);
        result.cost_reason = None;
        if read == 0 {
            result.cache_read_savings_nano_usd = Some(0);
        }
    }
    result
}

/// Popular flagship model families included when `include_popular` is enabled so fresh gateways
/// have accurate cost capture immediately even before discovering models.
const POPULAR_MODELS: &[&str] = &[
    "claude-opus-4-6",
    "claude-sonnet-4-6",
    "claude-haiku-4-5",
    "claude-opus-4-5",
    "claude-sonnet-4-5",
    "claude-opus-4",
    "claude-sonnet-4",
    "claude-3-7-sonnet-20250219",
    "claude-3-5-sonnet-20241022",
    "claude-3-5-haiku-20241022",
    "gpt-5",
    "gpt-5-mini",
    "gpt-5-nano",
    "gpt-4.1",
    "gpt-4.1-mini",
    "gpt-4.1-nano",
    "gpt-4o",
    "gpt-4o-mini",
    "o4-mini",
    "o3",
    "o3-mini",
    "o1",
    "gemini-2.5-pro",
    "gemini-2.5-flash",
    "gemini-2.0-flash",
    "deepseek-chat",
    "deepseek-reasoner",
    "grok-3",
    "grok-3-mini",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogPriceEntry {
    pub model: String,
    pub base: RateFields,
    pub tier: PriceTier,
}

/// Convert a decimal USD-per-token value (from number or string) into integer picoUSD/token.
pub fn quantize_usd_per_token(val: &Value) -> Option<i64> {
    let raw = if let Some(n) = val.as_f64() {
        if !n.is_finite() || n < 0.0 {
            return None;
        }
        n
    } else {
        let s = val.as_str()?;
        let parsed: f64 = s.trim().parse().ok()?;
        if !parsed.is_finite() || parsed < 0.0 {
            return None;
        }
        parsed
    };
    let pico = (raw * 1_000_000_000_000.0).round();
    if !pico.is_finite() || pico < 0.0 || pico > MAX_RATE_PICO as f64 {
        return None;
    }
    Some(pico as i64)
}

fn litellm_tier_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(input_cost_per_token|output_cost_per_token|cache_read_input_token_cost|cache_creation_input_token_cost)_above_(\d+)k_tokens$")
            .expect("valid litellm tier regex")
    })
}

fn project_litellm_entry(model: &str, obj: &serde_json::Map<String, Value>) -> CatalogPriceEntry {
    let base = RateFields {
        input: obj
            .get("input_cost_per_token")
            .and_then(quantize_usd_per_token),
        output: obj
            .get("output_cost_per_token")
            .and_then(quantize_usd_per_token),
        cache_read: obj
            .get("cache_read_input_token_cost")
            .and_then(quantize_usd_per_token),
        cache_write: obj
            .get("cache_creation_input_token_cost")
            .and_then(quantize_usd_per_token),
    };

    let mut by_threshold: BTreeMap<i64, RateFields> = BTreeMap::new();
    for (k, v) in obj {
        if let Some(caps) = litellm_tier_re().captures(k) {
            let field_name = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let thresh_k: i64 = caps
                .get(2)
                .and_then(|m| m.as_str().parse().ok())
                .unwrap_or(0);
            if thresh_k <= 0 {
                continue;
            }
            let threshold = thresh_k.saturating_mul(1000);
            let amount = quantize_usd_per_token(v);
            let rates = by_threshold.entry(threshold).or_default();
            match field_name {
                "input_cost_per_token" => rates.input = amount,
                "output_cost_per_token" => rates.output = amount,
                "cache_read_input_token_cost" => rates.cache_read = amount,
                "cache_creation_input_token_cost" => rates.cache_write = amount,
                _ => {}
            }
        }
    }

    let tier = if by_threshold.is_empty() {
        PriceTier::default()
    } else if by_threshold.len() == 1 {
        let (&threshold, rates) = by_threshold.iter().next().unwrap();
        if rates.input.is_some() && rates.output.is_some() {
            PriceTier {
                state: TierState::Supported,
                threshold_tokens: Some(threshold),
                rates: rates.clone(),
            }
        } else {
            PriceTier {
                state: TierState::Unsupported,
                threshold_tokens: Some(threshold),
                rates: RateFields::default(),
            }
        }
    } else {
        let (&threshold, _) = by_threshold.iter().next().unwrap();
        PriceTier {
            state: TierState::Unsupported,
            threshold_tokens: Some(threshold),
            rates: RateFields::default(),
        }
    };

    CatalogPriceEntry {
        model: model.to_string(),
        base,
        tier,
    }
}

/// Select relevant entries from LiteLLM's `model_prices_and_context_window.json`.
pub fn parse_litellm_catalog(
    catalog: &Value,
    observed_models: &[String],
    include_popular: bool,
    max_entries: usize,
) -> (Vec<CatalogPriceEntry>, usize) {
    let Some(map) = catalog.as_object() else {
        return (Vec::new(), 0);
    };
    let total_catalog = map.len();

    let mut families: HashMap<String, Vec<String>> = HashMap::new();
    for model in map.keys() {
        if model == "sample_spec" || !valid_model_name(model) {
            continue;
        }
        if let Some(family) = model_price_candidates(model).pop() {
            families.entry(family).or_default().push(model.clone());
        }
    }
    for group in families.values_mut() {
        group.sort();
    }

    let mut targets: Vec<String> = Vec::new();
    let mut seen_targets: HashSet<String> = HashSet::new();
    for m in observed_models {
        if valid_model_name(m) && seen_targets.insert(m.clone()) {
            targets.push(m.clone());
        }
    }
    if include_popular {
        for &m in POPULAR_MODELS {
            if seen_targets.insert(m.to_string()) {
                targets.push(m.to_string());
            }
        }
    }

    let mut picked: BTreeMap<String, CatalogPriceEntry> = BTreeMap::new();
    let try_pick = |name: &str, picked: &mut BTreeMap<String, CatalogPriceEntry>| -> bool {
        if picked.contains_key(name) {
            return true;
        }
        if picked.len() >= max_entries || name == "sample_spec" || !valid_model_name(name) {
            return false;
        }
        let Some(obj) = map.get(name).and_then(|v| v.as_object()) else {
            return false;
        };
        let entry = project_litellm_entry(name, obj);
        if !entry.base.has_any() {
            return false;
        }
        picked.insert(name.to_string(), entry);
        true
    };

    for model in &targets {
        if picked.len() >= max_entries {
            break;
        }
        let candidates = model_price_candidates(model);
        let mut matched_direct = false;
        for cand in &candidates {
            if try_pick(cand, &mut picked) {
                matched_direct = true;
                break;
            }
        }
        if !matched_direct {
            if let Some(family_key) = candidates.last() {
                if let Some(group) = families.get(family_key) {
                    // Prefer unprefixed entries first so we don't blow the budget with 20 cloud aliases
                    let mut sorted: Vec<&String> = group.iter().collect();
                    sorted.sort_by_key(|s| (s.contains('/'), s.len(), s.as_str()));
                    for cand in sorted.into_iter().take(4) {
                        if picked.len() >= max_entries {
                            break;
                        }
                        try_pick(cand, &mut picked);
                    }
                }
            }
        }
    }

    (picked.into_values().collect(), total_catalog)
}

/// Select relevant entries from OpenRouter's `GET https://openrouter.ai/api/v1/models` response.
pub fn parse_openrouter_catalog(
    catalog: &Value,
    observed_models: &[String],
    include_popular: bool,
    max_entries: usize,
) -> (Vec<CatalogPriceEntry>, usize) {
    let Some(items) = catalog.get("data").and_then(|v| v.as_array()) else {
        return (Vec::new(), 0);
    };
    let total_catalog = items.len();

    let mut by_id: HashMap<String, CatalogPriceEntry> = HashMap::new();
    let mut families: HashMap<String, Vec<String>> = HashMap::new();
    for item in items {
        let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        if !valid_model_name(id) {
            continue;
        }
        let Some(pricing) = item.get("pricing").and_then(|v| v.as_object()) else {
            continue;
        };
        let base = RateFields {
            input: pricing.get("prompt").and_then(quantize_usd_per_token),
            output: pricing.get("completion").and_then(quantize_usd_per_token),
            cache_read: pricing
                .get("input_cache_read")
                .and_then(quantize_usd_per_token),
            cache_write: pricing
                .get("input_cache_write")
                .and_then(quantize_usd_per_token),
        };
        if !base.has_any() {
            continue;
        }
        let clean_name = id.split_once('/').map(|(_, r)| r).unwrap_or(id).to_string();
        let store_name = if valid_model_name(&clean_name) && !by_id.contains_key(&clean_name) {
            clean_name
        } else {
            id.to_string()
        };
        if let Some(fam) = model_price_candidates(&store_name).pop() {
            families.entry(fam).or_default().push(store_name.clone());
        }
        by_id.insert(
            store_name.clone(),
            CatalogPriceEntry {
                model: store_name,
                base,
                tier: PriceTier::default(),
            },
        );
    }

    let mut targets: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for m in observed_models {
        if valid_model_name(m) && seen.insert(m.clone()) {
            targets.push(m.clone());
        }
    }
    if include_popular {
        for &m in POPULAR_MODELS {
            if seen.insert(m.to_string()) {
                targets.push(m.to_string());
            }
        }
    }

    let mut picked: BTreeMap<String, CatalogPriceEntry> = BTreeMap::new();
    for model in &targets {
        if picked.len() >= max_entries {
            break;
        }
        let candidates = model_price_candidates(model);
        let mut matched = false;
        for cand in &candidates {
            if let Some(entry) = by_id.get(cand) {
                picked.insert(entry.model.clone(), entry.clone());
                matched = true;
                break;
            }
        }
        if !matched {
            if let Some(fam) = candidates.last().and_then(|f| families.get(f)) {
                for cand in fam.iter().take(2) {
                    if picked.len() >= max_entries {
                        break;
                    }
                    if let Some(entry) = by_id.get(cand) {
                        picked.insert(entry.model.clone(), entry.clone());
                    }
                }
            }
        }
    }

    (picked.into_values().collect(), total_catalog)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn price_resolution_and_exact_cost_capture() {
        let record = PriceRecord {
            model: "claude-sonnet-4".to_string(),
            catalog_imported: true,
            catalog_base: RateFields {
                input: Some(3_000_000),    // $3 / 1M tokens -> 3_000_000 picoUSD / token
                output: Some(15_000_000),  // $15 / 1M tokens
                cache_read: Some(300_000), // $0.30 / 1M tokens
                cache_write: Some(3_750_000),
            },
            override_base: RateFields::default(),
            catalog_tier: PriceTier::default(),
            override_tier: RateFields::default(),
        };
        let idx = build_price_index(&[record], &[]);
        let res = resolve_price(&idx, Some("anthropic/claude-sonnet-4-20250514"));
        assert_eq!(res.match_type, MatchType::Normalized);
        assert_eq!(res.priced_model.as_deref(), Some("claude-sonnet-4"));

        let captured = price_usage(
            &idx,
            &res,
            "anthropic",
            &TokenUsage {
                input: Some(1000),
                output: Some(500),
                cache: Some(2000),
                cache_write: None,
            },
        );
        // input: 1000 * 3_000_000 = 3_000_000_000 pico = 3_000_000 nano ($0.003)
        // output: 500 * 15_000_000 = 7_500_000_000 pico = 7_500_000 nano ($0.0075)
        // cache_read: 2000 * 300_000 = 600_000_000 pico = 600_000 nano ($0.0006)
        // total = 11_100_000 nano ($0.0111)
        assert_eq!(captured.cost_nano_usd, Some(11_100_000));
        assert_eq!(captured.cost_reason, None);
        // savings = (3_000_000 - 300_000) * 2000 / 1000 = 5_400_000 nano
        assert_eq!(captured.cache_read_savings_nano_usd, Some(5_400_000));
    }

    #[test]
    fn litellm_and_openrouter_catalog_parsers_extract_rates_and_tiers() {
        let litellm = serde_json::json!({
            "sample_spec": { "input_cost_per_token": 0.01 },
            "claude-sonnet-4": {
                "input_cost_per_token": 0.000003,
                "output_cost_per_token": 0.000015,
                "cache_read_input_token_cost": 0.0000003,
                "cache_creation_input_token_cost": 0.00000375,
                "input_cost_per_token_above_200k_tokens": 0.000006,
                "output_cost_per_token_above_200k_tokens": 0.0000225
            }
        });
        let (entries, total) = parse_litellm_catalog(
            &litellm,
            &["anthropic/claude-sonnet-4-20250514".to_string()],
            false,
            100,
        );
        assert_eq!(total, 2);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].model, "claude-sonnet-4");
        assert_eq!(entries[0].base.input, Some(3_000_000));
        assert_eq!(entries[0].base.output, Some(15_000_000));
        assert_eq!(entries[0].base.cache_read, Some(300_000));
        assert_eq!(entries[0].base.cache_write, Some(3_750_000));
        assert_eq!(entries[0].tier.state, TierState::Supported);
        assert_eq!(entries[0].tier.threshold_tokens, Some(200_000));
        assert_eq!(entries[0].tier.rates.input, Some(6_000_000));

        let openrouter = serde_json::json!({
            "data": [{
                "id": "openai/gpt-4o",
                "pricing": {
                    "prompt": "0.0000025",
                    "completion": "0.00001",
                    "input_cache_read": "0.00000125"
                }
            }]
        });
        let (or_entries, or_total) =
            parse_openrouter_catalog(&openrouter, &["gpt-4o".to_string()], false, 100);
        assert_eq!(or_total, 1);
        assert_eq!(or_entries.len(), 1);
        assert_eq!(or_entries[0].model, "gpt-4o");
        assert_eq!(or_entries[0].base.input, Some(2_500_000));
        assert_eq!(or_entries[0].base.output, Some(10_000_000));
        assert_eq!(or_entries[0].base.cache_read, Some(1_250_000));
    }
}
