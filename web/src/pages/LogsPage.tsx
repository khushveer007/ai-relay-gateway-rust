import { Fragment, useEffect, useState } from 'react';
import { ChevronDown, ChevronRight, Radio, RefreshCw, ScrollText } from 'lucide-react';
import { api, type LogRowDTO, type ProviderDTO } from '@/lib/api';
import { fmtMs, fmtNanoUsd, fmtNumber, fmtTime } from '@/lib/format';
import {
  Badge,
  Button,
  Card,
  Input,
  PageHeader,
  Select,
  StatusBadge,
  useToast,
} from '@/components/ui';

export function LogsPage({
  liveLogs,
  sseConnected,
}: {
  liveLogs: LogRowDTO[];
  sseConnected: boolean;
}) {
  const { toast } = useToast();
  const [logs, setLogs] = useState<LogRowDTO[]>([]);
  const [providers, setProviders] = useState<ProviderDTO[]>([]);
  const [nextBefore, setNextBefore] = useState<number | null>(null);
  const [statusFilter, setStatusFilter] = useState('');
  const [providerFilter, setProviderFilter] = useState('');
  const [modelFilter, setModelFilter] = useState('');
  const [liveEnabled, setLiveEnabled] = useState(true);
  const [expanded, setExpanded] = useState<Record<string, boolean>>({});
  const [loading, setLoading] = useState(true);

  const load = async (before?: number | null) => {
    setLoading(true);
    try {
      const qs = new URLSearchParams({ limit: '50' });
      if (before) qs.set('before', String(before));
      if (statusFilter) qs.set('status', statusFilter);
      if (providerFilter) qs.set('provider_id', providerFilter);
      if (modelFilter.trim()) qs.set('model', modelFilter.trim());
      const [lRes, pRes] = await Promise.all([
        api.get<{ logs: LogRowDTO[]; next_before: number | null }>(`/logs?${qs.toString()}`),
        api.get<{ providers: ProviderDTO[] }>('/providers'),
      ]);
      setProviders(pRes.providers);
      if (before) {
        setLogs((prev) => [...prev, ...lRes.logs]);
      } else {
        setLogs(lRes.logs);
      }
      setNextBefore(lRes.next_before);
    } catch (e) {
      toast((e as Error).message, 'error');
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void load();
  }, [statusFilter, providerFilter]);

  const providerMap = new Map(providers.map((p) => [p.id, p.name]));

  // Merge live SSE logs at top when live mode is active and filters match
  const merged = (() => {
    if (!liveEnabled) return logs;
    const seen = new Set(logs.map((l) => l.request_id).filter(Boolean));
    const filteredLive = liveLogs.filter((l) => {
      if (l.request_id && seen.has(l.request_id)) return false;
      if (providerFilter && String(l.provider_id ?? '') !== providerFilter) return false;
      if (statusFilter === 'ok' && ((l.status ?? 0) < 200 || (l.status ?? 0) >= 300)) return false;
      if (statusFilter === 'error' && (l.status ?? 0) >= 200 && (l.status ?? 0) < 300) return false;
      if (statusFilter === 'failover' && l.failovers <= 0) return false;
      if (modelFilter.trim() && !(l.model ?? '').toLowerCase().includes(modelFilter.toLowerCase())) return false;
      return true;
    });
    return [...filteredLive, ...logs];
  })();

  return (
    <div>
      <PageHeader
        title="Live Request Logs"
        description="Inspect real-time proxied requests, failover attempt trails, gateway vs upstream latency, tokens, and costs."
        actions={
          <>
            <Button
              variant={liveEnabled ? 'default' : 'outline'}
              size="sm"
              onClick={() => setLiveEnabled((v) => !v)}
            >
              <Radio className={`h-3.5 w-3.5 ${liveEnabled && sseConnected ? 'animate-pulse' : ''}`} />
              {liveEnabled ? (sseConnected ? 'Live SSE' : 'Connecting…') : 'Paused'}
            </Button>
            <Button variant="outline" size="sm" onClick={() => void load()} disabled={loading}>
              <RefreshCw className={`h-3.5 w-3.5 ${loading ? 'animate-spin' : ''}`} />
              Refresh
            </Button>
          </>
        }
      />

      <Card className="mb-4 p-3.5">
        <div className="flex flex-wrap items-center gap-2.5">
          <Select value={statusFilter} onChange={(e) => setStatusFilter(e.target.value)}>
            <option value="">All Statuses</option>
            <option value="ok">2xx Success</option>
            <option value="error">Errors</option>
            <option value="failover">Failovers Only</option>
          </Select>
          <Select value={providerFilter} onChange={(e) => setProviderFilter(e.target.value)}>
            <option value="">All Providers</option>
            {providers.map((p) => (
              <option key={p.id} value={String(p.id)}>
                {p.name}
              </option>
            ))}
          </Select>
          <div className="w-56">
            <Input
              value={modelFilter}
              onChange={(e) => setModelFilter(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void load();
              }}
              placeholder="Filter by model…"
            />
          </div>
          <Button variant="secondary" size="sm" onClick={() => void load()}>
            Apply
          </Button>
        </div>
      </Card>

      <Card className="overflow-hidden">
        <div className="overflow-x-auto">
          <table className="w-full text-left text-xs">
            <thead className="border-b border-[var(--border)] bg-[var(--surface-2)] text-[var(--muted)]">
              <tr>
                <th className="w-8 px-3 py-3" />
                <th className="px-3 py-3">Time</th>
                <th className="px-3 py-3">Status</th>
                <th className="px-3 py-3">Model / Path</th>
                <th className="px-3 py-3">Provider</th>
                <th className="px-3 py-3">Latency / TTFB</th>
                <th className="px-3 py-3">Tokens / Cost</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-[var(--border)]">
              {merged.length === 0 ? (
                <tr>
                  <td colSpan={7} className="px-4 py-10 text-center text-sm text-[var(--muted)]">
                    <ScrollText className="mx-auto mb-2 h-6 w-6 opacity-50" />
                    No request logs recorded yet.
                  </td>
                </tr>
              ) : (
                merged.map((row, idx) => {
                  const rowKey = row.request_id ?? String(row.id ?? `${row.ts}-${idx}`);
                  const isOpen = !!expanded[rowKey];
                  const ok = (row.status ?? 0) >= 200 && (row.status ?? 0) < 300;
                  return (
                    <Fragment key={rowKey}>
                      <tr
                        className="cursor-pointer hover:bg-[var(--surface-2)]/50"
                        onClick={() => setExpanded((prev) => ({ ...prev, [rowKey]: !prev[rowKey] }))}
                      >
                        <td className="px-3 py-2.5 text-[var(--muted)]">
                          {isOpen ? <ChevronDown className="h-3.5 w-3.5" /> : <ChevronRight className="h-3.5 w-3.5" />}
                        </td>
                        <td className="px-3 py-2.5 font-mono whitespace-nowrap">{fmtTime(row.ts)}</td>
                        <td className="px-3 py-2.5 whitespace-nowrap">
                          <div className="flex items-center gap-1.5">
                            <Badge tone={ok ? 'success' : 'danger'}>{row.status ?? '—'}</Badge>
                            {row.stream && <Badge tone="info">SSE</Badge>}
                            {row.failovers > 0 && <Badge tone="warning">+{row.failovers} failover</Badge>}
                          </div>
                        </td>
                        <td className="px-3 py-2.5">
                          <div className="font-mono font-medium">{row.model ?? '—'}</div>
                          <div className="text-[11px] text-[var(--muted)]">{row.path}</div>
                        </td>
                        <td className="px-3 py-2.5">
                          {row.provider_id ? providerMap.get(row.provider_id) ?? `#${row.provider_id}` : '—'}
                        </td>
                        <td className="px-3 py-2.5 font-mono whitespace-nowrap">
                          <div>{fmtMs(row.latency_ms)} / {fmtMs(row.ttfb_ms)}</div>
                          <div className="text-[10px] text-[var(--muted)]">gw {fmtMs(row.gateway_overhead_ms)}</div>
                        </td>
                        <td className="px-3 py-2.5 font-mono whitespace-nowrap">
                          <div>
                            {fmtNumber(row.input_tokens)} → {fmtNumber(row.output_tokens)}
                          </div>
                          <div className="text-[10px] text-[var(--muted)]">{fmtNanoUsd(row.cost_nano_usd)}</div>
                        </td>
                      </tr>
                      {isOpen && (
                        <tr className="bg-[var(--bg)]">
                          <td colSpan={7} className="px-6 py-4">
                            <div className="space-y-2 text-xs">
                              {row.error && (
                                <div className="rounded border border-red-500/30 bg-red-500/10 p-2 text-red-500 font-mono">
                                  {row.error}
                                </div>
                              )}
                              <div className="flex flex-wrap gap-4 text-[var(--muted)]">
                                <span>Request ID: <code className="text-[var(--fg)]">{row.request_id ?? '—'}</code></span>
                                <span>Upstream Model: <code className="text-[var(--fg)]">{row.upstream_model ?? '—'}</code></span>
                                <span>Cache Read: <strong className="text-[var(--fg)]">{fmtNumber(row.cache_tokens)}</strong></span>
                                <span>Cache Write: <strong className="text-[var(--fg)]">{fmtNumber(row.cache_write_tokens)}</strong></span>
                              </div>
                              {row.attempts && row.attempts.length > 0 && (
                                <div className="mt-2">
                                  <div className="mb-1 font-semibold">Attempt Trail ({row.attempts.length})</div>
                                  <div className="space-y-1">
                                    {row.attempts.map((a, i) => (
                                      <div
                                        key={i}
                                        className="flex flex-wrap items-center gap-2 rounded border border-[var(--border)] bg-[var(--surface)] px-2.5 py-1.5 font-mono"
                                      >
                                        <span className="text-[var(--muted)]">#{i + 1}</span>
                                        <span>{a.provider}/{a.key}</span>
                                        <StatusBadge status={a.action} />
                                        <span>HTTP {a.status}</span>
                                        <span className="text-[var(--muted)]">{a.ms}ms</span>
                                        {a.reason && <span className="text-red-500 truncate max-w-md">{a.reason}</span>}
                                      </div>
                                    ))}
                                  </div>
                                </div>
                              )}
                            </div>
                          </td>
                        </tr>
                      )}
                    </Fragment>
                  );
                })
              )}
            </tbody>
          </table>
        </div>
        {nextBefore && (
          <div className="border-t border-[var(--border)] p-3 text-center">
            <Button variant="outline" size="sm" onClick={() => void load(nextBefore)} disabled={loading}>
              Load Older Logs
            </Button>
          </div>
        )}
      </Card>
    </div>
  );
}
