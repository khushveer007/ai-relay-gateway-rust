use crate::db::models::{GatewayKey, GatewayModelTarget, Provider, Route, WireFormat};
use crate::db::ConfigSnapshot;
use crate::domain::model_map::{glob_match, supports_model};

/// Route resolution precedence:
/// 1. Explicit gateway key route binding (`gateway_key.route_id`)
/// 2. First non-default route (ordered by `position, id`) whose `model_patterns` match `model`
/// 3. Default route (`is_default == true`)
pub fn resolve_route<'a>(
    config: &'a ConfigSnapshot,
    gateway_key: &GatewayKey,
    model: Option<&str>,
) -> Option<&'a Route> {
    if let Some(route_id) = gateway_key.route_id {
        if let Some(bound) = config.routes.iter().find(|r| r.id == route_id) {
            return Some(bound);
        }
    }
    if let Some(m) = model {
        for route in &config.routes {
            if route.is_default {
                continue;
            }
            if route.model_patterns.iter().any(|pat| glob_match(pat, m)) {
                return Some(route);
            }
        }
    }
    config.routes.iter().find(|r| r.is_default)
}

/// Filter a route's ordered provider chain to enabled providers that support the requested format
/// (or explicit translation) and model allowlist.
pub fn candidate_providers<'a>(
    config: &'a ConfigSnapshot,
    route: &Route,
    format: WireFormat,
    model: Option<&str>,
) -> Vec<&'a Provider> {
    route
        .provider_ids
        .iter()
        .filter_map(|pid| config.providers.get(pid))
        .filter(|p| p.enabled && supports_format(p, format) && supports_model(p, model))
        .collect()
}

pub fn resolve_gateway_model<'a>(
    gateway_key: &'a GatewayKey,
    model: &str,
) -> Option<&'a GatewayModelTarget> {
    gateway_key.model_map.get(model).or_else(|| {
        gateway_key
            .model_map
            .iter()
            .find(|(pattern, _)| {
                (pattern.contains('*') || pattern.contains('?')) && glob_match(pattern, model)
            })
            .map(|(_, target)| target)
    })
}

pub fn mapped_provider<'a>(
    config: &'a ConfigSnapshot,
    target: &GatewayModelTarget,
    format: WireFormat,
) -> Option<&'a Provider> {
    config
        .providers
        .get(&target.provider_id)
        .filter(|provider| provider.enabled && supports_format(provider, format))
}

fn supports_format(provider: &Provider, format: WireFormat) -> bool {
    if provider.formats.contains(&format) {
        return true;
    }
    if provider.protocol_mode == crate::db::models::ProtocolMode::Translate {
        // Explicit translation supported between openai-chat and anthropic
        match format {
            WireFormat::OpenAiChat => provider.formats.contains(&WireFormat::Anthropic),
            WireFormat::Anthropic => provider.formats.contains(&WireFormat::OpenAiChat),
            WireFormat::OpenAiResponses
            | WireFormat::OpenAiImageGeneration
            | WireFormat::OpenAiImageEdit => false,
        }
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::models::Settings;
    use crate::domain::pricing::PriceIndex;
    use std::collections::HashMap;

    fn mock_config() -> ConfigSnapshot {
        ConfigSnapshot {
            version: 1,
            providers: HashMap::new(),
            keys_by_provider: HashMap::new(),
            routes: vec![
                Route {
                    id: 2,
                    name: "claude".to_string(),
                    model_patterns: vec!["claude-*".to_string()],
                    is_default: false,
                    position: 10,
                    provider_ids: vec![1],
                },
                Route {
                    id: 3,
                    name: "pinned-vip".to_string(),
                    model_patterns: vec![],
                    is_default: false,
                    position: 20,
                    provider_ids: vec![2],
                },
                Route {
                    id: 1,
                    name: "default".to_string(),
                    model_patterns: vec![],
                    is_default: true,
                    position: 1000,
                    provider_ids: vec![3],
                },
            ],
            rules: vec![],
            gateway_keys_by_hash: HashMap::new(),
            settings: Settings::default(),
            prices: PriceIndex::default(),
        }
    }

    #[test]
    fn route_precedence_key_binding_then_pattern_then_default() {
        let cfg = mock_config();
        let bound_key = GatewayKey {
            id: 1,
            name: "vip".into(),
            key_hash: "h".into(),
            key_prefix: "sk-gw-1".into(),
            route_id: Some(3),
            model_map: std::collections::BTreeMap::new(),
            rpm_limit: None,
            max_concurrency: None,
            spend_limit_nano_usd: None,
            spend_total_nano_usd: 0,
            enabled: true,
            disabled_reason: None,
            last_used_at: None,
            created_at: 0,
        };
        assert_eq!(
            resolve_route(&cfg, &bound_key, Some("claude-3-5-sonnet"))
                .unwrap()
                .id,
            3
        );

        let auto_key = GatewayKey {
            route_id: None,
            ..bound_key
        };
        assert_eq!(
            resolve_route(&cfg, &auto_key, Some("claude-3-5-sonnet"))
                .unwrap()
                .id,
            2
        );
        assert_eq!(
            resolve_route(&cfg, &auto_key, Some("gpt-4o")).unwrap().id,
            1
        );
    }

    #[test]
    fn gateway_model_mapping_prefers_exact_name_then_matches_globs() {
        let key = GatewayKey {
            id: 1,
            name: "mapped".into(),
            key_hash: "h".into(),
            key_prefix: "sk-gw-1".into(),
            route_id: None,
            model_map: std::collections::BTreeMap::from([
                (
                    "gpt-6-*".into(),
                    GatewayModelTarget {
                        provider_id: 1,
                        model: "gpt-6.1-sol".into(),
                    },
                ),
                (
                    "gpt-6.3-astra".into(),
                    GatewayModelTarget {
                        provider_id: 2,
                        model: "gpt-6.3-astra".into(),
                    },
                ),
            ]),
            rpm_limit: None,
            max_concurrency: None,
            spend_limit_nano_usd: None,
            spend_total_nano_usd: 0,
            enabled: true,
            disabled_reason: None,
            last_used_at: None,
            created_at: 0,
        };

        assert_eq!(
            resolve_gateway_model(&key, "gpt-6-luna").unwrap().model,
            "gpt-6.1-sol"
        );
        assert_eq!(
            resolve_gateway_model(&key, "gpt-6.3-astra")
                .unwrap()
                .provider_id,
            2
        );
        assert!(resolve_gateway_model(&key, "gpt-5").is_none());
    }
}
