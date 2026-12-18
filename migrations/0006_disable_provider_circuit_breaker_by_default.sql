-- Disable provider circuit-breaker isolation and retry-budget throttling by default
-- so intermittent upstream errors are retried instead of locking out providers.
UPDATE providers
SET cb_failure_threshold = 0
WHERE cb_failure_threshold > 0;

UPDATE settings
SET value = '0'
WHERE key = 'retry_budget_percent';
