-- Remove key cooldown periods: reactivate any rate-limited keys and clear rule cooldowns.
UPDATE provider_keys
SET status = 'active',
    status_reason = NULL,
    status_code = NULL,
    cooldown_until = NULL
WHERE status = 'rate_limited' OR cooldown_until IS NOT NULL;

UPDATE error_rules
SET cooldown_s = NULL
WHERE cooldown_s IS NOT NULL;

UPDATE error_rules
SET note = 'HTTP 403 without a known message -> try next key/provider without cooldown'
WHERE provider_id IS NULL
  AND status_codes = '403'
  AND note = 'HTTP 403 without a known message -> skip key for 10 min';

UPDATE error_rules
SET note = 'HTTP 429 without quota text -> try next key/provider without cooldown (Retry-After honored)'
WHERE provider_id IS NULL
  AND status_codes = '429'
  AND note = 'HTTP 429 without quota text -> cooldown (Retry-After honored)';
