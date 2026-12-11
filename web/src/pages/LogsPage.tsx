import { Fragment, useCallback, useEffect, useRef, useState } from 'react';
import { Button, Chip, Surface } from '@heroui/react';
import { ChevronDown, ChevronRight } from 'lucide-react';
import { ConsoleFeedback, ConsolePageHeader, ConsoleSelect, ConsoleTextField } from '@/components/console-ui';
import { api, type LogRowDTO, type ProviderDTO } from '@/lib/api';
import { fmtMs, fmtNanoUsd, fmtNumber, fmtTime } from '@/lib/format';

const statusOptions = [
  { value: 'all', label: 'All statuses' },
  { value: 'ok', label: '2xx success' },
  { value: 'error', label: 'Errors' },
  { value: 'failover', label: 'Failovers only' },
];
const blankFilters = { status: 'all', provider: 'all', model: '' };
const foldModel = (text: string) => text.replace(/[A-Z]/g, (letter) => letter.toLowerCase());
const detailCurrency = new Intl.NumberFormat('en-US', {
  style: 'currency',
  currency: 'USD',
  maximumFractionDigits: 9,
});

function logIdentity(row: LogRowDTO) {
  if (row.request_id) return `request-${row.request_id}`;
  if (row.id != null) return `log-${row.id}`;
  return null;
}

function isSuccess(status: number) {
  return status >= 200 && status < 300;
}

function matchesFilters(row: LogRowDTO, filters: typeof blankFilters) {
  if (filters.provider !== 'all' && String(row.provider_id) !== filters.provider) return false;
  if (filters.status === 'ok' && (row.status == null || !isSuccess(row.status))) return false;
  if (filters.status === 'error' && (row.status == null || isSuccess(row.status))) return false;
  if (filters.status === 'failover' && row.failovers <= 0) return false;
  // SQLite lower() folds ASCII only.
  return !filters.model || foldModel(row.model ?? '').includes(foldModel(filters.model));
}

function unavailable(value: string | number | null | undefined) {
  return value == null || value === '' ? 'Unavailable' : value;
}

function mergeLogs(live: LogRowDTO[], durable: LogRowDTO[], filters: typeof blankFilters) {
  const merged = new Map<string, LogRowDTO>();
  for (const row of live) {
    const key = logIdentity(row);
    if (key && !merged.has(key) && matchesFilters(row, filters)) merged.set(key, row);
  }

  // Replacing a Map value keeps its position and therefore the mounted disclosure.
  const seen = new Set<string>();
  for (const row of durable) {
    const key = logIdentity(row);
    if (key && !seen.has(key)) {
      if (matchesFilters(row, filters)) merged.set(key, row);
      else merged.delete(key);
      seen.add(key);
    }
  }
  return merged;
}

export function LogsPage({
  liveLogs,
  sseConnected,
  sseEverConnected,
}: {
  liveLogs: LogRowDTO[];
  sseConnected: boolean;
  sseEverConnected: boolean;
}) {
  const [history, setHistory] = useState<{ logs: LogRowDTO[]; next_before: number | null } | null>(null);
  const [providers, setProviders] = useState<ProviderDTO[]>([]);
  const [providerReadFailed, setProviderReadFailed] = useState(false);
  const [draft, setDraft] = useState(blankFilters);
  const [applied, setApplied] = useState(blankFilters);
  const [pausedLogs, setPausedLogs] = useState<LogRowDTO[] | null>(null);
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [loading, setLoading] = useState(true);
  const [failedRead, setFailedRead] = useState<{ before: number | null } | null>(null);
  const logRequest = useRef<AbortController | null>(null);
  const providerRequest = useRef<AbortController | null>(null);

  const readHistory = useCallback(async (filters: typeof blankFilters, before: number | null = null) => {
    logRequest.current?.abort();
    const controller = new AbortController();
    logRequest.current = controller;
    setLoading(true);
    setFailedRead(null);
    if (before == null) setHistory((previous) => previous && { ...previous, next_before: null });

    const query = new URLSearchParams({ limit: '50' });
    if (before != null) query.set('before', String(before));
    if (filters.status !== 'all') query.set('status', filters.status);
    if (filters.provider !== 'all') query.set('provider_id', filters.provider);
    if (filters.model) query.set('model', filters.model);

    try {
      const result = await api.get<NonNullable<typeof history>>(`/logs?${query}`, { signal: controller.signal });
      if (controller.signal.aborted) return;
      setHistory((previous) => ({
        logs: before != null && previous ? [...previous.logs, ...result.logs] : result.logs,
        next_before: result.next_before,
      }));
    } catch {
      if (!controller.signal.aborted) setFailedRead({ before });
    } finally {
      if (!controller.signal.aborted) setLoading(false);
    }
  }, []);

  const readProviders = useCallback(async () => {
    providerRequest.current?.abort();
    const controller = new AbortController();
    providerRequest.current = controller;
    setProviderReadFailed(false);
    try {
      const result = await api.get<{ providers: ProviderDTO[] }>('/providers', { signal: controller.signal });
      if (!controller.signal.aborted) setProviders(result.providers);
    } catch {
      if (!controller.signal.aborted) setProviderReadFailed(true);
    }
  }, []);

  useEffect(() => {
    void readHistory(blankFilters);
    void readProviders();
    return () => {
      logRequest.current?.abort();
      providerRequest.current?.abort();
    };
  }, [readHistory, readProviders]);

  const applyFilters = (filters: typeof blankFilters) => {
    const next = { ...filters, model: filters.model.trim() };
    setApplied(next);
    void readHistory(next);
  };
  const providerNames = new Map(providers.map((provider) => [provider.id, provider.name]));
  const keyHints = new Map(providers.flatMap((provider) => provider.keys.map((key) => [key.id, key.alias || key.key_hint] as const)));
  const rows = mergeLogs(pausedLogs ?? liveLogs, history?.logs ?? [], applied);
  const filtered = applied.status !== 'all' || applied.provider !== 'all' || Boolean(applied.model);
  const connection = sseConnected ? 'Live' : sseEverConnected ? 'Reconnecting to live updates…' : 'Connecting to live updates…';

  const toggleDetails = (key: string) => setExpanded((previous) => {
    const next = new Set(previous);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    return next;
  });

  return (
    <div className="min-w-0">
      <ConsolePageHeader
        title="Live request logs"
        actions={(
          <>
            <span role="status" className="inline-flex items-center gap-2 text-sm text-foreground">
              <span aria-hidden="true" className={`size-2 shrink-0 rounded-full ${sseConnected ? 'bg-success' : sseEverConnected ? 'bg-warning' : 'bg-default'}`} />
              {connection}
              {pausedLogs && <span>· Live rows paused</span>}
            </span>
            <Button variant="secondary" onPress={() => setPausedLogs(pausedLogs ? null : liveLogs)}>
              {pausedLogs ? 'Resume live logs' : 'Pause live logs'}
            </Button>
            <Button aria-disabled={loading} variant="outline" onPress={() => { if (!loading) void readHistory(applied); }}>
              Refresh logs
            </Button>
          </>
        )}
      />

      <form className="mb-4 grid min-w-0 items-end gap-3 sm:grid-cols-3 xl:grid-cols-[1fr_1fr_1fr_auto]" onSubmit={(event) => {
        event.preventDefault();
        applyFilters(draft);
      }}>
        <ConsoleSelect label="Status" options={statusOptions} value={draft.status} onChange={(status) => setDraft({ ...draft, status })} />
        <ConsoleSelect label="Provider" options={[
          { value: 'all', label: 'All providers' },
          ...providers.map((provider) => ({ value: String(provider.id), label: provider.name })),
        ]} value={draft.provider} onChange={(provider) => setDraft({ ...draft, provider })} />
        <ConsoleTextField label="Model" value={draft.model} onChange={(model) => setDraft({ ...draft, model })} />
        <div className="flex flex-wrap gap-2 sm:col-span-3 xl:col-span-1">
          <Button className="[--button-fg:var(--eclipse)]" type="submit" variant="primary">Apply filters</Button>
          <Button type="button" variant="tertiary" onPress={() => {
            setDraft(blankFilters);
            applyFilters(blankFilters);
          }}>Clear filters</Button>
        </div>
      </form>

      <section aria-label="Request history" className="min-w-0 space-y-3">
        {providerReadFailed && (
          <ConsoleFeedback state="partial" title="Provider names could not be refreshed." onRetry={() => void readProviders()} retryLabel="Retry providers" />
        )}
        {loading && <ConsoleFeedback state="loading" title={history ? 'Loading request history…' : 'Loading request logs…'} />}
        {failedRead && (
          <ConsoleFeedback
            state={rows.size ? 'stale' : 'error'}
            title={failedRead.before != null ? 'Older logs could not be loaded.' : 'Request history could not be loaded.'}
            description={rows.size ? 'Showing the available requests.' : undefined}
            onRetry={() => void readHistory(applied, failedRead.before)}
            retryLabel={failedRead.before != null ? 'Retry older logs' : 'Retry request history'}
          />
        )}
        <Surface className="min-w-0 rounded-xl border border-border">
          <div
            role="region"
            aria-label="Request logs table"
            tabIndex={0}
            className="@container overflow-x-auto rounded-xl focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent"
          >
            <table className="w-full min-w-[54rem] text-left text-sm">
              <thead className="border-b border-separator bg-surface-secondary">
                <tr>
                  <th scope="col" className="w-14 px-3 py-3"><span className="sr-only">Details</span></th>
                  <th scope="col" className="px-3 py-3">Time</th>
                  <th scope="col" className="px-3 py-3">Status</th>
                  <th scope="col" className="px-3 py-3">Model / path</th>
                  <th scope="col" className="px-3 py-3">Provider</th>
                  <th scope="col" className="px-3 py-3">Latency / TTFB</th>
                  <th scope="col" className="px-3 py-3">Tokens / cost</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-separator">
                {[...rows].map(([key, row]) => {
                  const isOpen = expanded.has(key);
                  const detailId = `details-${encodeURIComponent(key)}`;
                  const requestLabel = row.request_id ?? `log ${row.id}`;
                  const providerName = row.provider_id == null ? 'Unavailable' : providerNames.get(row.provider_id) ?? `Provider #${row.provider_id}`;
                  return (
                    <Fragment key={key}>
                      <tr>
                        <td className="px-3 py-2 align-top">
                          <Button
                            aria-controls={isOpen ? detailId : undefined}
                            aria-expanded={isOpen}
                            aria-label={`${isOpen ? 'Hide' : 'Show'} details for ${requestLabel}`}
                            isIconOnly
                            onPress={() => toggleDetails(key)}
                            size="sm"
                            variant="tertiary"
                            className="min-h-11 min-w-11"
                          >
                            {isOpen ? <ChevronDown aria-hidden="true" className="size-4" /> : <ChevronRight aria-hidden="true" className="size-4" />}
                          </Button>
                        </td>
                        <td className="whitespace-nowrap px-3 py-2 font-mono align-top">{fmtTime(row.ts)}</td>
                        <td className="px-3 py-2 align-top">
                          <div className="flex flex-wrap gap-1">
                            <Chip color={row.status == null ? 'default' : isSuccess(row.status) ? 'success' : 'danger'} size="sm" variant="soft">{row.status ?? 'Unavailable'}</Chip>
                            {row.stream && <Chip size="sm" variant="soft">SSE</Chip>}
                            {row.failovers > 0 && <Chip color="warning" size="sm" variant="soft">{row.failovers} failover</Chip>}
                          </div>
                        </td>
                        <td className="max-w-58 wrap-anywhere px-3 py-2 align-top">
                          <div className="font-mono font-medium">{row.model ?? 'Unavailable'}</div>
                          <div className="text-xs text-foreground/80">{row.path ?? 'Unavailable'}</div>
                        </td>
                        <td className="max-w-44 wrap-anywhere px-3 py-2 align-top">{providerName}</td>
                        <td className="whitespace-nowrap px-3 py-2 font-mono align-top">
                          <div>{fmtMs(row.latency_ms)} / {fmtMs(row.ttfb_ms)}</div>
                          <div className="text-xs text-foreground/80">Gateway {fmtMs(row.gateway_overhead_ms)}</div>
                        </td>
                        <td className="whitespace-nowrap px-3 py-2 font-mono align-top">
                          <div>{fmtNumber(row.input_tokens)} / {fmtNumber(row.output_tokens)}</div>
                          <div className="text-xs text-foreground/80">{fmtNanoUsd(row.cost_nano_usd)}</div>
                        </td>
                      </tr>
                      {isOpen && (
                        <tr className="bg-surface-secondary">
                          <td id={detailId} colSpan={7} className="p-0">
                            <div className="sticky left-0 w-[100cqw] space-y-3 wrap-anywhere p-4">
                              <h2 className="font-semibold">Attempts</h2>
                              {row.attempts?.length ? (
                                <ol className="list-decimal space-y-2 pl-5">
                                  {row.attempts.map((attempt, index) => (
                                    <li key={index}>
                                      <p><span className="font-medium">{attempt.provider}</span> / {attempt.key} · {attempt.model}</p>
                                      <p>{attempt.action} · HTTP {attempt.status} · {fmtMs(attempt.ms)}</p>
                                      <p className="text-foreground/80">Reason: {unavailable(attempt.reason)}</p>
                                    </li>
                                  ))}
                                </ol>
                              ) : <p className="text-foreground/80">No attempts recorded</p>}
                              <section aria-label="Request context" className="space-y-2">
                                <h3 className="font-semibold">Request context</h3>
                                <dl className="grid gap-3 sm:grid-cols-2">
                                  <div><dt className="font-medium">Request ID</dt><dd className="font-mono">{unavailable(row.request_id)}</dd></div>
                                  <div><dt className="font-medium">Log ID</dt><dd className="font-mono">{row.id ?? 'Pending history'}</dd></div>
                                  <div><dt className="font-medium">Requested model</dt><dd className="font-mono">{unavailable(row.model)}</dd></div>
                                  <div><dt className="font-medium">Upstream model</dt><dd className="font-mono">{unavailable(row.upstream_model)}</dd></div>
                                  <div><dt className="font-medium">Provider</dt><dd>{providerName}</dd></div>
                                  <div><dt className="font-medium">Key</dt><dd>{row.key_id == null ? 'Unavailable' : keyHints.get(row.key_id) ?? `Key #${row.key_id}`}</dd></div>
                                  <div><dt className="font-medium">Status</dt><dd>{row.status == null ? 'Unavailable' : `HTTP ${row.status}`}</dd></div>
                                  <div><dt className="font-medium">Error</dt><dd>{unavailable(row.error)}</dd></div>
                                </dl>
                              </section>
                              <section aria-label="Timing" className="space-y-2">
                                <h3 className="font-semibold">Timing</h3>
                                <dl className="grid gap-3 sm:grid-cols-2">
                                  <div><dt className="font-medium">Client time to first byte</dt><dd>{row.ttfb_ms == null ? 'Unavailable' : `${row.ttfb_ms} ms`}</dd></div>
                                  <div><dt className="font-medium">Upstream time to first byte</dt><dd>{row.upstream_ttfb_ms == null ? 'Unavailable' : `${row.upstream_ttfb_ms} ms`}</dd></div>
                                  <div><dt className="font-medium">Total latency</dt><dd>{row.latency_ms == null ? 'Unavailable' : `${row.latency_ms} ms`}</dd></div>
                                  <div><dt className="font-medium">Gateway overhead</dt><dd>{row.gateway_overhead_ms == null ? 'Unavailable' : `${row.gateway_overhead_ms} ms`}</dd></div>
                                </dl>
                              </section>
                              <section aria-label="Usage" className="space-y-2">
                                <h3 className="font-semibold">Usage</h3>
                                <dl className="grid gap-3 sm:grid-cols-2">
                                  <div><dt className="font-medium">Input tokens</dt><dd>{row.input_tokens?.toLocaleString() ?? 'Unavailable'}</dd></div>
                                  <div><dt className="font-medium">Output tokens</dt><dd>{row.output_tokens?.toLocaleString() ?? 'Unavailable'}</dd></div>
                                  <div><dt className="font-medium">Cache read tokens</dt><dd>{row.cache_tokens?.toLocaleString() ?? 'Unavailable'}</dd></div>
                                  <div><dt className="font-medium">Cache write tokens</dt><dd>{row.cache_write_tokens?.toLocaleString() ?? 'Unavailable'}</dd></div>
                                </dl>
                              </section>
                              <section aria-label="Pricing" className="space-y-2">
                                <h3 className="font-semibold">Pricing</h3>
                                <dl className="grid gap-3 sm:grid-cols-2">
                                  <div><dt className="font-medium">Estimated cost</dt><dd>{row.cost_nano_usd == null ? 'Unavailable' : detailCurrency.format(row.cost_nano_usd / 1e9)}</dd></div>
                                  <div><dt className="font-medium">Cache read savings</dt><dd>{row.cache_read_savings_nano_usd == null ? 'Unavailable' : detailCurrency.format(row.cache_read_savings_nano_usd / 1e9)}</dd></div>
                                  <div><dt className="font-medium">Priced model</dt><dd className="font-mono">{unavailable(row.priced_model)}</dd></div>
                                  <div><dt className="font-medium">Pricing reason</dt><dd>{unavailable(row.cost_reason)}</dd></div>
                                  <div><dt className="font-medium">Price match type</dt><dd>{unavailable(row.price_match_type)}</dd></div>
                                  <div><dt className="font-medium">Tier threshold</dt><dd>{row.price_tier_threshold_tokens == null ? 'Unavailable' : `${row.price_tier_threshold_tokens.toLocaleString()} tokens`}</dd></div>
                                </dl>
                              </section>
                            </div>
                          </td>
                        </tr>
                      )}
                    </Fragment>
                  );
                })}
              </tbody>
            </table>
          </div>
          {!rows.size && !loading && !failedRead && (
            <div className="p-5">
              <p className="font-medium">{filtered ? 'No requests match these filters' : 'No request logs recorded'}</p>
              <p className="mt-1 text-sm text-foreground/80">{filtered ? 'Change or clear the filters.' : 'Send a request through the gateway, then refresh logs.'}</p>
            </div>
          )}
          {history && (history.next_before != null || (!loading && !failedRead && rows.size > 0)) && (
            <div className="border-t border-separator p-3">
              {history.next_before != null ? (
                <Button aria-disabled={loading} variant="outline" onPress={() => {
                  if (!loading) void readHistory(applied, history.next_before);
                }}>Load older logs</Button>
              ) : <p className="text-sm text-foreground/80">End of request logs</p>}
            </div>
          )}
        </Surface>
      </section>
    </div>
  );
}
