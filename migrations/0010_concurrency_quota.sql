-- A reserved concurrency slot can be busy even when the account has credit.
-- Match before the global balance rule at priority 10, after provider overrides.
INSERT INTO error_rules (priority, status_codes, body_regex, action, note)
SELECT 9, '429',
       '并发保留额度已用尽|concurrency reserve quota[^".]{0,48}(exhausted|exceeded|used up)',
       'RATE_LIMITED', 'Temporary concurrency reserve exhaustion'
WHERE NOT EXISTS (
    SELECT 1 FROM error_rules
    WHERE provider_id IS NULL AND status_codes = '429'
      AND note = 'Temporary concurrency reserve exhaustion'
);

-- Older versions saved the rejection message without its HTTP status.
UPDATE provider_keys
SET status = 'active', status_reason = NULL, status_code = NULL,
    status_changed_at = CAST(unixepoch('subsec') * 1000 AS INTEGER),
    cooldown_until = NULL, next_recheck_at = NULL
WHERE status = 'exhausted'
  AND (status_code IS NULL OR status_code = 429)
  AND (status_reason LIKE '当前线路类型的普通并发保留额度已用尽，请稍后重试%'
       OR status_reason LIKE 'The normal concurrency reserve quota for the current line type has been exhausted. Please try again later%');
