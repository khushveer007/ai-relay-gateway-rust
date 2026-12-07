-- AI Relay Gateway (Rust): Complete initial schema
-- All timestamps are Unix epoch milliseconds.

CREATE TABLE providers (
  id                     INTEGER PRIMARY KEY AUTOINCREMENT,
  name                   TEXT    NOT NULL UNIQUE,
  provider_type          TEXT    NOT NULL DEFAULT 'relay',            -- relay | openai | anthropic | openai-responses | custom
  base_url               TEXT    NOT NULL,
  formats                TEXT    NOT NULL DEFAULT '["anthropic","openai-chat","openai-responses"]',
  protocol_mode          TEXT    NOT NULL DEFAULT 'passthrough',      -- passthrough | translate
  key_strategy           TEXT    NOT NULL DEFAULT 'sequential',       -- sequential | round_robin | weighted
  model_map              TEXT    NOT NULL DEFAULT '{}',               -- JSON {"client-model or glob": "upstream-model"}
  models                 TEXT    NOT NULL DEFAULT '[]',               -- JSON array fetched from /v1/models
  models_fetched_at      INTEGER,
  model_allowlist        INTEGER NOT NULL DEFAULT 0,
  balance_mode           TEXT    NOT NULL DEFAULT 'standard',         -- standard | custom | none
  balance_path           TEXT,
  balance_field          TEXT,
  balance_divisor        REAL    NOT NULL DEFAULT 1,
  recheck_mode           TEXT    NOT NULL DEFAULT 'auto',             -- auto | balance | manual
  recheck_hours          REAL    NOT NULL DEFAULT 6,
  test_model             TEXT,
  parse_usage            INTEGER NOT NULL DEFAULT 1,
  timeout_ms             INTEGER NOT NULL DEFAULT 60000,
  stream_idle_timeout_ms INTEGER NOT NULL DEFAULT 90000,
  max_concurrency        INTEGER NOT NULL DEFAULT 0,                  -- 0 = unlimited
  cb_failure_threshold   INTEGER NOT NULL DEFAULT 5,
  cb_cooldown_s          INTEGER NOT NULL DEFAULT 60,
  extra_headers          TEXT    NOT NULL DEFAULT '{}',
  enabled                INTEGER NOT NULL DEFAULT 1,
  health_status          TEXT    NOT NULL DEFAULT 'unknown',          -- unknown | healthy | degraded | unhealthy
  last_health_check_at   INTEGER,
  last_health_error      TEXT,
  created_at             INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER))
);

CREATE TABLE provider_keys (
  id                 INTEGER PRIMARY KEY AUTOINCREMENT,
  provider_id        INTEGER NOT NULL REFERENCES providers(id) ON DELETE CASCADE,
  alias              TEXT    NOT NULL DEFAULT '',
  key_enc            TEXT    NOT NULL,                                -- v1:<base64(nonce[12] || ct+tag)> or legacy base64
  key_version        INTEGER NOT NULL DEFAULT 1,
  key_hint           TEXT    NOT NULL DEFAULT '',
  priority           INTEGER NOT NULL DEFAULT 0,                      -- lower = tried first
  weight             INTEGER NOT NULL DEFAULT 1,                      -- for weighted strategy (>= 1)
  max_concurrency    INTEGER,                                         -- NULL = inherit provider default; 0 = unlimited
  status             TEXT    NOT NULL DEFAULT 'active',               -- active | exhausted | rate_limited | invalid | disabled
  status_reason      TEXT,
  status_code        INTEGER,
  status_changed_at  INTEGER,
  cooldown_until     INTEGER,
  next_recheck_at    INTEGER,
  balance            REAL,
  balance_checked_at INTEGER,
  created_at         INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER))
);
CREATE INDEX idx_provider_keys_provider ON provider_keys(provider_id, priority, id);
CREATE INDEX idx_provider_keys_status ON provider_keys(status, cooldown_until, next_recheck_at);

CREATE TABLE routes (
  id             INTEGER PRIMARY KEY AUTOINCREMENT,
  name           TEXT    NOT NULL UNIQUE,
  model_patterns TEXT    NOT NULL DEFAULT '[]',
  is_default     INTEGER NOT NULL DEFAULT 0,
  position       INTEGER NOT NULL DEFAULT 0,
  created_at     INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER))
);
CREATE INDEX idx_routes_position ON routes(position, id);

CREATE TABLE route_providers (
  route_id    INTEGER NOT NULL REFERENCES routes(id) ON DELETE CASCADE,
  provider_id INTEGER NOT NULL REFERENCES providers(id) ON DELETE CASCADE,
  position    INTEGER NOT NULL,
  PRIMARY KEY (route_id, provider_id)
);
CREATE INDEX idx_route_providers_order ON route_providers(route_id, position);

CREATE TABLE error_rules (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  provider_id  INTEGER REFERENCES providers(id) ON DELETE CASCADE,
  priority     INTEGER NOT NULL DEFAULT 100,
  status_codes TEXT    NOT NULL DEFAULT '',
  body_regex   TEXT,
  action       TEXT    NOT NULL,                                      -- EXHAUSTED | INVALID_KEY | RATE_LIMITED | UPSTREAM_ERROR | CLIENT_ERROR
  cooldown_s   INTEGER,
  note         TEXT,
  enabled      INTEGER NOT NULL DEFAULT 1,
  origin       TEXT    NOT NULL DEFAULT 'rule'                        -- rule | drop_list
);
CREATE INDEX idx_error_rules_eval ON error_rules(enabled, provider_id, priority, id);

CREATE TABLE gateway_keys (
  id              INTEGER PRIMARY KEY AUTOINCREMENT,
  name            TEXT    NOT NULL,
  key_hash        TEXT    NOT NULL UNIQUE,
  key_prefix      TEXT    NOT NULL,
  route_id        INTEGER REFERENCES routes(id) ON DELETE SET NULL,
  rpm_limit       INTEGER,                                            -- NULL = unlimited
  max_concurrency INTEGER,                                            -- NULL = unlimited
  enabled         INTEGER NOT NULL DEFAULT 1,
  last_used_at    INTEGER,
  created_at      INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER))
);

CREATE TABLE request_logs (
  id                          INTEGER PRIMARY KEY AUTOINCREMENT,
  ts                          INTEGER NOT NULL,
  request_id                  TEXT,
  gateway_key_id              INTEGER,
  route_id                    INTEGER,
  format                      TEXT,
  path                        TEXT,
  model                       TEXT,
  upstream_model              TEXT,
  provider_id                 INTEGER,
  key_id                      INTEGER,
  status                      INTEGER,
  stream                      INTEGER NOT NULL DEFAULT 0,
  latency_ms                  INTEGER,
  gateway_overhead_ms         INTEGER,
  upstream_ttfb_ms            INTEGER,
  ttfb_ms                     INTEGER,
  input_tokens                INTEGER,
  output_tokens               INTEGER,
  cache_tokens                INTEGER,
  cache_write_tokens          INTEGER,
  cost_nano_usd               INTEGER,
  cost_reason                 TEXT CHECK (cost_reason IN ('unpriced', 'no_usage')),
  priced_model                TEXT,
  price_match_type            TEXT CHECK (price_match_type IN ('pinned', 'exact', 'normalized', 'ambiguous', 'none')),
  price_tier_threshold_tokens INTEGER,
  cache_read_savings_nano_usd INTEGER,
  failovers                   INTEGER NOT NULL DEFAULT 0,
  attempts                    TEXT,
  error                       TEXT
);
CREATE INDEX idx_request_logs_ts ON request_logs(ts);
CREATE INDEX idx_request_logs_provider_ts ON request_logs(provider_id, ts);
CREATE INDEX idx_request_logs_key_ts ON request_logs(gateway_key_id, ts);
CREATE INDEX idx_request_logs_upstream_model ON request_logs(upstream_model COLLATE BINARY)
  WHERE upstream_model IS NOT NULL AND upstream_model <> '';

CREATE TABLE model_prices (
  model            TEXT    NOT NULL COLLATE BINARY PRIMARY KEY,
  catalog_base     TEXT    NOT NULL DEFAULT '{}',
  override_base    TEXT    NOT NULL DEFAULT '{}',
  catalog_tier     TEXT    NOT NULL DEFAULT '{"state":"base","threshold_tokens":null,"rates":{}}',
  override_tier    TEXT    NOT NULL DEFAULT '{}',
  catalog_imported INTEGER NOT NULL DEFAULT 0 CHECK (catalog_imported IN (0, 1))
) STRICT;

CREATE TABLE model_price_aliases (
  upstream_model TEXT NOT NULL COLLATE BINARY PRIMARY KEY,
  priced_model   TEXT NOT NULL COLLATE BINARY REFERENCES model_prices(model) ON DELETE CASCADE
) STRICT;

CREATE TRIGGER model_price_capacity BEFORE INSERT ON model_prices
WHEN NOT EXISTS (SELECT 1 FROM model_prices WHERE model = NEW.model) AND (SELECT COUNT(*) FROM model_prices) >= 600
BEGIN
  SELECT RAISE(ABORT, 'model_price_capacity');
END;

CREATE TRIGGER model_alias_capacity BEFORE INSERT ON model_price_aliases
WHEN NOT EXISTS (SELECT 1 FROM model_price_aliases WHERE upstream_model = NEW.upstream_model) AND (SELECT COUNT(*) FROM model_price_aliases) >= 1024
BEGIN
  SELECT RAISE(ABORT, 'model_alias_capacity');
END;

CREATE TABLE daily_cost_rollup (
  day_start_ms                INTEGER NOT NULL CHECK (day_start_ms >= 0 AND day_start_ms % 86400000 = 0),
  upstream_model              TEXT    NOT NULL COLLATE BINARY,
  provider_id                 INTEGER NOT NULL CHECK (provider_id >= 0),
  gateway_key_id              INTEGER NOT NULL CHECK (gateway_key_id >= 0),
  request_count               INTEGER NOT NULL CHECK (request_count >= 0),
  priced_count                INTEGER NOT NULL CHECK (priced_count >= 0),
  unpriced_count              INTEGER NOT NULL CHECK (unpriced_count >= 0),
  no_usage_count              INTEGER NOT NULL CHECK (no_usage_count >= 0),
  legacy_count                INTEGER NOT NULL CHECK (legacy_count >= 0),
  cost_nano_usd               INTEGER NOT NULL CHECK (cost_nano_usd >= 0),
  cache_read_tokens           INTEGER NOT NULL CHECK (cache_read_tokens >= 0),
  cache_write_tokens          INTEGER NOT NULL CHECK (cache_write_tokens >= 0),
  cache_read_savings_nano_usd INTEGER NOT NULL,
  cache_savings_known_count   INTEGER NOT NULL CHECK (cache_savings_known_count >= 0),
  PRIMARY KEY (day_start_ms, upstream_model, provider_id, gateway_key_id)
) STRICT;

CREATE TABLE cost_rollup_progress (
  id                 INTEGER PRIMARY KEY CHECK (id = 1),
  before_day_ms      INTEGER NOT NULL CHECK (before_day_ms >= 0 AND before_day_ms % 86400000 = 0),
  through_request_id INTEGER NOT NULL CHECK (through_request_id >= 0)
) STRICT;

INSERT INTO cost_rollup_progress (id, before_day_ms, through_request_id) VALUES (1, 0, 0);

CREATE TRIGGER request_logs_require_cost_rollup BEFORE DELETE ON request_logs
WHEN NOT EXISTS (
  SELECT 1 FROM cost_rollup_progress
  WHERE id = 1 AND OLD.ts < before_day_ms AND OLD.id <= through_request_id
)
BEGIN
  SELECT RAISE(ABORT, 'cost_rollup_required');
END;

CREATE TABLE settings (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE admin_sessions (
  token_hash   TEXT    PRIMARY KEY,
  csrf_token   TEXT    NOT NULL,
  created_at   INTEGER NOT NULL,
  expires_at   INTEGER NOT NULL,
  last_seen_at INTEGER NOT NULL,
  ip_address   TEXT,
  user_agent   TEXT
);
CREATE INDEX idx_admin_sessions_expires ON admin_sessions(expires_at);

CREATE TABLE audit_logs (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  ts          INTEGER NOT NULL,
  actor       TEXT    NOT NULL DEFAULT 'admin',
  ip_address  TEXT,
  action      TEXT    NOT NULL,
  target_type TEXT,
  target_id   TEXT,
  summary     TEXT    NOT NULL,
  status      TEXT    NOT NULL DEFAULT 'ok'
);
CREATE INDEX idx_audit_logs_ts ON audit_logs(ts);

-- ------------------------------------------------------------------ seeds

INSERT INTO settings (key, value) VALUES
  ('log_retention_days', '14'),
  ('max_attempts', '10'),
  ('balance_refresh_hours', '6'),
  ('model_refresh_hours', '12'),
  ('health_check_interval_s', '300'),
  ('request_timeout_ms', '180000'),
  ('stream_idle_timeout_ms', '90000'),
  ('retry_budget_percent', '25'),
  ('retry_base_backoff_ms', '200'),
  ('config_version', '1'),
  ('cost_capture_since_ms', CAST(CAST(unixepoch('subsec') * 1000 AS INTEGER) AS TEXT));

INSERT INTO routes (name, model_patterns, is_default, position)
VALUES ('default', '[]', 1, 1000);

INSERT INTO error_rules (provider_id, priority, status_codes, body_regex, action, cooldown_s, note, enabled, origin) VALUES
  (NULL, 10, '',
   'insufficient[_ ]?(quota|balance|credit|funds)|余额不足|额度不足|额度已用尽|预扣费|quota[^"]{0,40}(exceeded|exhausted|insufficient|used up)|credit balance is too low|out of credits|balance[^"]{0,30}(insufficient|not enough|too low|exhausted)|billing[_ ]?(hard[_ ]?limit|not[_ ]?active)|exceeded your current quota|payment required',
   'EXHAUSTED', NULL, 'Out-of-balance messages (OpenAI, Anthropic, new-api / one-api, Chinese relays)', 1, 'rule'),
  (NULL, 20, '402', NULL, 'EXHAUSTED', NULL, 'HTTP 402 Payment Required', 1, 'rule'),
  (NULL, 30, '',
   'invalid[_ ]?(api[_ ]?key|token|x-api-key|authentication)|incorrect api key|api key not valid|无效的令牌|令牌已过期|令牌已被禁用|令牌状态不可用|token[^"]{0,30}(expired|disabled|not found|invalid)|authentication[_ ]?error',
   'INVALID_KEY', NULL, 'Invalid / expired / disabled key messages', 1, 'rule'),
  (NULL, 35, '',
   'model_not_found|no available channel|无可用渠道|not supported model|model[^"]{0,60}(not found|not available|does not exist|not supported)',
   'UPSTREAM_ERROR', NULL, 'Model not available on this relay -> try next provider', 1, 'rule'),
  (NULL, 40, '401', NULL, 'INVALID_KEY', NULL, 'HTTP 401 Unauthorized', 1, 'rule'),
  (NULL, 50, '403', NULL, 'RATE_LIMITED', 600, 'HTTP 403 without a known message -> skip key for 10 min', 1, 'rule'),
  (NULL, 60, '429', NULL, 'RATE_LIMITED', 60, 'HTTP 429 without quota text -> cooldown (Retry-After honored)', 1, 'rule'),
  (NULL, 70, '408,500-599', NULL, 'UPSTREAM_ERROR', NULL, 'Server errors / overloaded (529) -> next provider', 1, 'rule'),
  (NULL, 80, '400-499', NULL, 'CLIENT_ERROR', NULL, 'Other 4xx -> return to client, no retry', 1, 'rule');
