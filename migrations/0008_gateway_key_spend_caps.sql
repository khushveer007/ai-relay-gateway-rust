ALTER TABLE gateway_keys ADD COLUMN spend_limit_nano_usd INTEGER
  CHECK (spend_limit_nano_usd IS NULL OR spend_limit_nano_usd >= 0);
ALTER TABLE gateway_keys ADD COLUMN spend_total_nano_usd INTEGER NOT NULL DEFAULT 0
  CHECK (spend_total_nano_usd >= 0);
ALTER TABLE gateway_keys ADD COLUMN disabled_reason TEXT
  CHECK (disabled_reason IN ('manual', 'spend_limit', 'unknown_cost'));

UPDATE gateway_keys
SET disabled_reason = 'manual'
WHERE enabled = 0;

-- Retained logs can overlap a rollup. A late log for a completed day can
-- also be newer than its cursor. Only exclude rows covered by both bounds.
WITH charges AS (
    SELECT gateway_key_id, cost_nano_usd FROM daily_cost_rollup
    UNION ALL
    SELECT logs.gateway_key_id, logs.cost_nano_usd
    FROM request_logs AS logs
    JOIN cost_rollup_progress AS progress ON progress.id = 1
    WHERE logs.cost_nano_usd IS NOT NULL
      AND (logs.id > progress.through_request_id OR logs.ts >= progress.before_day_ms)
), totals AS (
    SELECT gateway_key_id, SUM(cost_nano_usd) AS spend
    FROM charges
    GROUP BY gateway_key_id
)
UPDATE gateway_keys
SET spend_total_nano_usd = totals.spend
FROM totals
WHERE gateway_keys.id = totals.gateway_key_id;
