export type WireFormat = 'anthropic' | 'openai-chat' | 'openai-responses' | 'openai-image-generation' | 'openai-image-edit';
export type ErrorAction = 'EXHAUSTED' | 'INVALID_KEY' | 'RATE_LIMITED' | 'UPSTREAM_ERROR' | 'CLIENT_ERROR';
export type KeyStatus = 'active' | 'exhausted' | 'rate_limited' | 'invalid' | 'disabled';
export type KeyStrategy = 'sequential' | 'round_robin' | 'weighted';
export type BalanceMode = 'standard' | 'custom' | 'none';
export type RecheckMode = 'auto' | 'balance' | 'manual';
export type ProtocolMode = 'passthrough' | 'translate';

export interface ProviderKeyDTO {
  id: number;
  provider_id: number;
  provider_name?: string;
  alias: string;
  key_hint: string;
  priority: number;
  weight: number;
  max_concurrency: number | null;
  status: KeyStatus;
  status_reason: string | null;
  status_code: number | null;
  status_changed_at: number | null;
  cooldown_until: number | null;
  next_recheck_at: number | null;
  balance: number | null;
  balance_checked_at: number | null;
  in_flight?: number;
  created_at: number;
}

export interface CircuitDTO {
  provider_id: number;
  state: 'closed' | 'open' | 'half_open';
  consecutive_failures: number;
  open_until_ms: number | null;
  total_successes: number;
  total_failures: number;
  ewma_ttfb_ms: number;
  last_error: string | null;
}

export interface ProviderDTO {
  id: number;
  name: string;
  provider_type: string;
  base_url: string;
  formats: WireFormat[];
  protocol_mode: ProtocolMode;
  key_strategy: KeyStrategy;
  model_map: Record<string, string>;
  models: string[];
  models_fetched_at: number | null;
  model_allowlist: boolean;
  balance_mode: BalanceMode;
  balance_path: string | null;
  balance_field: string | null;
  balance_divisor: number;
  recheck_mode: RecheckMode;
  recheck_hours: number;
  test_model: string | null;
  parse_usage: boolean;
  supports_streaming: boolean;
  timeout_ms: number;
  stream_idle_timeout_ms: number;
  max_concurrency: number;
  cb_failure_threshold: number;
  cb_cooldown_s: number;
  extra_headers: Record<string, string>;
  enabled: boolean;
  health_status: string;
  last_health_check_at: number | null;
  last_health_error: string | null;
  drop_codes: string;
  drop_message: string;
  created_at: number;
  keys: ProviderKeyDTO[];
  routes: string[];
  circuit?: CircuitDTO;
}

export interface RouteDTO {
  id: number;
  name: string;
  model_patterns: string[];
  is_default: boolean;
  position: number;
  provider_ids: number[];
}

export interface ErrorRuleDTO {
  id: number;
  provider_id: number | null;
  priority: number;
  status_codes: string;
  body_regex: string | null;
  action: ErrorAction;
  cooldown_s: number | null;
  note: string | null;
  enabled: boolean;
  origin: 'rule' | 'drop_list';
}

export interface GatewayKeyDTO {
  id: number;
  name: string;
  key_prefix: string;
  route_id: number | null;
  model_map: Record<string, { provider_id: number; model: string }>;
  rpm_limit: number | null;
  max_concurrency: number | null;
  spend_limit_nano_usd: string | null;
  spend_total_nano_usd: string;
  enabled: boolean;
  disabled_reason: 'manual' | 'spend_limit' | 'unknown_cost' | null;
  last_used_at: number | null;
  created_at: number;
}

export interface SettingsDTO {
  log_retention_days: number;
  max_attempts: number;
  balance_refresh_hours: number;
  model_refresh_hours: number;
  health_check_interval_s: number;
  request_timeout_ms: number;
  stream_idle_timeout_ms: number;
  retry_budget_percent: number;
  retry_base_backoff_ms: number;
  keep_retrying_pending_requests: boolean;
  config_version: number;
}

export interface AttemptDTO {
  provider_id: number;
  provider: string;
  key_id: number;
  key: string;
  model: string;
  status: number;
  action: string;
  reason?: string;
  ms: number;
}

export interface LogRowDTO {
  id?: number;
  ts: number;
  request_id?: string | null;
  gateway_key_id: number | null;
  route_id: number | null;
  format: string | null;
  path: string | null;
  model: string | null;
  upstream_model: string | null;
  provider_id: number | null;
  key_id: number | null;
  status: number | null;
  stream: boolean;
  latency_ms: number | null;
  gateway_overhead_ms: number | null;
  upstream_ttfb_ms: number | null;
  ttfb_ms: number | null;
  input_tokens: number | null;
  output_tokens: number | null;
  cache_tokens: number | null;
  cache_write_tokens: number | null;
  cost_nano_usd: number | null;
  cost_reason: string | null;
  priced_model: string | null;
  price_match_type?: string | null;
  price_tier_threshold_tokens?: number | null;
  cache_read_savings_nano_usd?: number | null;
  failovers: number;
  attempts: AttemptDTO[];
  error: string | null;
}

export interface StatsDTO {
  hours: number;
  bucket_ms: number;
  since: number;
  totals: {
    requests: number;
    ok: number;
    failovered: number;
    input_tokens: number;
    output_tokens: number;
    cache_tokens: number;
    cache_write_tokens: number;
    cost_nano_usd: number;
    cache_savings_nano_usd: number;
    avg_latency: number | null;
    avg_ttfb: number | null;
    avg_gateway_overhead: number | null;
  };
  by_provider: Array<{
    provider_id: number;
    requests: number;
    ok: number;
    input_tokens: number;
    output_tokens: number;
    cost_nano_usd: number;
    avg_ttfb: number | null;
  }>;
  by_key: Array<{
    key_id: number;
    requests: number;
    input_tokens: number;
    output_tokens: number;
    last_used: number | null;
  }>;
  by_model: Array<{
    model: string;
    requests: number;
    input_tokens: number;
    output_tokens: number;
    cost_nano_usd: number;
  }>;
  series: Array<{
    bucket: number;
    requests: number;
    errors: number;
    failovers: number;
    input_tokens: number;
    output_tokens: number;
    cache_tokens?: number;
    cost_nano_usd?: number;
    cache_savings_nano_usd?: number;
    avg_latency?: number | null;
    avg_ttfb?: number | null;
  }>;
  actions: Array<{ action: string; count: number }>;
  key_failures: Array<{ key_id: number; action: string; count: number }>;
}

export interface HealthDTO {
  uptime_s: number;
  version: string;
  config_version: number;
  total_requests_since_boot: number;
  db_size_bytes: number;
  request_log_rows: number;
  providers: Array<{
    provider_id: number;
    name: string;
    base_url: string;
    enabled: boolean;
    cb_failure_threshold?: number;
    health_status: string;
    last_health_check_at: number | null;
    last_health_error: string | null;
    circuit: CircuitDTO;
    keys: {
      total: number;
      active: number;
      exhausted: number;
      rate_limited: number;
      invalid: number;
      disabled: number;
      in_flight: number;
    };
  }>;
}

export interface AuditLogDTO {
  id: number;
  ts: number;
  actor: string;
  ip_address: string | null;
  action: string;
  target_type: string | null;
  target_id: string | null;
  summary: string;
  status: string;
}

export interface RateFields {
  input: number | null;
  output: number | null;
  cache_read: number | null;
  cache_write: number | null;
}

export interface PriceDTO {
  model: string;
  catalog_imported: boolean;
  catalog_base: RateFields;
  override_base: RateFields;
  effective_base: RateFields;
  catalog_tier: { state: 'base' | 'supported' | 'unsupported'; threshold_tokens: number | null; rates: RateFields };
  override_tier: RateFields;
  effective_tier: { state: 'base' | 'supported' | 'unsupported'; threshold_tokens: number | null; rates: RateFields };
}

export interface ModelPriceResolutionDTO {
  upstream_model: string;
  priced_model: string | null;
  match_type: 'pinned' | 'exact' | 'normalized' | 'ambiguous' | 'none';
  candidates: string[];
}

export class ApiError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

let csrfToken = '';
let sessionGeneration = 0;
let unauthorizedOwner: { generation: number; callback: () => void } | null = null;

export function setCsrfToken(token: string) {
  csrfToken = token;
}

export function setSessionGeneration(generation: number) {
  sessionGeneration = generation;
}

export function setUnauthorizedHandler(fn: () => void, generation = sessionGeneration) {
  const owner = { generation, callback: fn };
  unauthorizedOwner = owner;
  return () => {
    if (unauthorizedOwner === owner) unauthorizedOwner = null;
  };
}

interface RequestOptions {
  signal?: AbortSignal;
}

function fetchAdmin(method: string, path: string, body?: unknown, options?: RequestOptions) {
  const headers: Record<string, string> = {};
  const init: RequestInit = { method, credentials: 'same-origin', headers, signal: options?.signal };
  if (method !== 'GET' && method !== 'HEAD') {
    headers['content-type'] = 'application/json';
    if (csrfToken) headers['x-csrf-token'] = csrfToken;
    init.body = JSON.stringify(body ?? {});
  }

  return fetch(`/api/admin${path}`, init);
}

async function readJson(res: Response, options?: RequestOptions) {
  const text = await res.text();
  options?.signal?.throwIfAborted();
  if (text.trim()) {
    try {
      return { data: JSON.parse(text) as unknown, parsed: true };
    } catch {
      // Error responses may contain plain text or an empty body.
    }
  }
  return { data: undefined, parsed: false };
}

function checkResponse(res: Response, data: unknown, path: string, requestGeneration: number) {
  if (res.ok) return;
  const errMsg =
    data && typeof data === 'object' && typeof (data as { error?: unknown }).error === 'string'
      ? (data as { error: string }).error
      : '';

  if (res.status === 401) {
    const isAuthEndpoint = path === '/session' || path === '/login' || path === '/logout';
    if (!isAuthEndpoint && requestGeneration === sessionGeneration && unauthorizedOwner?.generation === requestGeneration) {
      unauthorizedOwner.callback();
    }
    throw new ApiError(401, errMsg || (path === '/login' ? 'Incorrect admin password' : 'Session expired'));
  }
  throw new ApiError(res.status, errMsg || `HTTP ${res.status}`);
}

async function request<T>(method: string, path: string, body?: unknown, options?: RequestOptions): Promise<T> {
  const requestGeneration = sessionGeneration;
  const res = await fetchAdmin(method, path, body, options);
  const { data, parsed } = await readJson(res, options);
  checkResponse(res, data, path, requestGeneration);
  if (res.status === 204) return {} as T;
  if (!parsed) throw new ApiError(res.status, 'Invalid JSON response from gateway');
  return data as T;
}

async function download(path: string, options?: RequestOptions) {
  const requestGeneration = sessionGeneration;
  const res = await fetchAdmin('GET', path, undefined, options);
  if (!res.ok) {
    const { data } = await readJson(res, options);
    checkResponse(res, data, path, requestGeneration);
  }
  const disposition = res.headers.get('content-disposition') ?? '';
  const match = /(?:^|;)\s*filename\s*=\s*(?:"([^"]*)"|([^;]*))/i.exec(disposition);
  const filename = (match?.[1] ?? match?.[2])?.trim();
  const safeFilename = filename && filename !== '.' && filename !== '..' && !/[\\/\u0000-\u001f\u007f]/.test(filename) ? filename : undefined;
  const blob = await res.blob();
  options?.signal?.throwIfAborted();
  return { blob, filename: safeFilename };
}

export const api = {
  download,
  get: <T>(path: string, options?: RequestOptions) => request<T>('GET', path, undefined, options),
  post: <T>(path: string, body?: unknown, options?: RequestOptions) => request<T>('POST', path, body, options),
  put: <T>(path: string, body?: unknown, options?: RequestOptions) => request<T>('PUT', path, body, options),
  del: <T>(path: string, options?: RequestOptions) => request<T>('DELETE', path, {}, options),
};
