-- Uncapped gateway keys have no spend limit to enforce and should never be
-- disabled for unknown spend. Unlock any uncapped keys left in that state.
UPDATE gateway_keys
SET enabled = 1, disabled_reason = NULL
WHERE spend_limit_nano_usd IS NULL
  AND disabled_reason = 'unknown_cost';
