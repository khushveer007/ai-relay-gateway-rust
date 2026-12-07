use crate::db::models::Provider;

/// Case-insensitive glob matching supporting `*` (0+ chars) and `?` (1 char).
/// Iterative linear/polynomial matcher without backtracking blowup.
pub fn glob_match(pattern: &str, value: &str) -> bool {
    let pat: Vec<char> = pattern.trim().to_lowercase().chars().collect();
    let val: Vec<char> = value.to_lowercase().chars().collect();

    let (mut p, mut v) = (0usize, 0usize);
    let mut star_idx: Option<usize> = None;
    let mut match_idx: usize = 0;

    while v < val.len() {
        if p < pat.len() && (pat[p] == '?' || pat[p] == val[v]) {
            p += 1;
            v += 1;
        } else if p < pat.len() && pat[p] == '*' {
            star_idx = Some(p);
            match_idx = v;
            p += 1;
        } else if let Some(s) = star_idx {
            p = s + 1;
            match_idx += 1;
            v = match_idx;
        } else {
            return false;
        }
    }

    while p < pat.len() && pat[p] == '*' {
        p += 1;
    }
    p == pat.len()
}

/// Resolve the upstream model name for a provider:
/// 1. Exact key match in `model_map`
/// 2. Glob pattern match in `model_map`
/// 3. Original model name unchanged
pub fn map_model(provider: &Provider, model: &str) -> String {
    if let Some(target) = provider.model_map.get(model) {
        if !target.is_empty() {
            return target.clone();
        }
    }
    for (pattern, target) in &provider.model_map {
        if (pattern.contains('*') || pattern.contains('?'))
            && !target.is_empty()
            && glob_match(pattern, model)
        {
            return target.clone();
        }
    }
    model.to_string()
}

/// Whether a provider can serve the requested client model.
pub fn supports_model(provider: &Provider, model: Option<&str>) -> bool {
    let Some(model) = model else {
        return true;
    };
    if !provider.model_allowlist {
        return true;
    }
    if provider.model_map.contains_key(model) || map_model(provider, model) != model {
        return true;
    }
    provider.models.iter().any(|m| m == model)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_matches_wildcards_case_insensitively() {
        assert!(glob_match("claude-*", "claude-3-7-sonnet-20250219"));
        assert!(glob_match("CLAUDE-3-?-SONNET*", "claude-3-5-sonnet-latest"));
        assert!(glob_match("*", "anything"));
        assert!(!glob_match("gpt-4*", "claude-3-opus"));
        assert!(!glob_match("gpt-?", "gpt-4o"));
    }
}
