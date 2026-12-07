import { useEffect, useState } from 'react';
import {
  Area,
  AreaChart,
  CartesianGrid,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from 'recharts';
import { Activity, AlertTriangle, CheckCircle2, Clock, Coins, RefreshCw, ShieldAlert, Zap } from 'lucide-react';
import { api, type HealthDTO, type ProviderDTO, type StatsDTO } from '@/lib/api';
import { fmtBucketLabel, fmtMs, fmtNanoUsd, fmtNumber, fmtUptime } from '@/lib/format';
import { Badge, Button, Card, PageHeader, Select, StatusBadge } from '@/components/ui';

export function OverviewPage({ liveTick }: { liveTick: number }) {
  const [range, setRange] = useState<'1h' | '24h' | '7d'>('24h');
  const [stats, setStats] = useState<StatsDTO | null>(null);
  const [health, setHealth] = useState<HealthDTO | null>(null);
  const [providers, setProviders] = useState<ProviderDTO[]>([]);
  const [loading, setLoading] = useState(true);

  const load = async () => {
    setLoading(true);
    try {
      const [s, h, p] = await Promise.all([
        api.get<StatsDTO>(`/stats?range=${range}`),
        api.get<HealthDTO>('/health'),
        api.get<{ providers: ProviderDTO[] }>('/providers'),
      ]);
      setStats(s);
      setHealth(h);
      setProviders(p.providers);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void load();
  }, [range, liveTick]);

  const totals = stats?.totals;
  const successRate =
    totals && totals.requests > 0 ? ((totals.ok / totals.requests) * 100).toFixed(1) : '—';
  const totalTokens = (totals?.input_tokens ?? 0) + (totals?.output_tokens ?? 0);

  const providerMap = new Map(providers.map((p) => [p.id, p]));
  const openCircuits = health?.providers.filter((p) => p.circuit.state !== 'closed') ?? [];
  const brokenKeys = providers.flatMap((p) =>
    p.keys
      .filter((k) => k.status === 'invalid' || k.status === 'exhausted')
      .map((k) => ({ provider: p.name, key: k })),
  );

  const chartData = (stats?.series ?? []).map((pt) => ({
    label: fmtBucketLabel(pt.bucket, stats?.hours ?? 24),
    requests: pt.requests,
    errors: pt.errors,
    failovers: pt.failovers,
  }));

  return (
    <div>
      <PageHeader
        title="Overview & System Status"
        description={
          health
            ? `v${health.version} · Uptime ${fmtUptime(health.uptime_s)} · ${fmtNumber(health.total_requests_since_boot)} requests since boot`
            : 'Real-time gateway performance, provider distribution, and key health.'
        }
        actions={
          <>
            <Select value={range} onChange={(e) => setRange(e.target.value as '1h' | '24h' | '7d')}>
              <option value="1h">Last 1 hour</option>
              <option value="24h">Last 24 hours</option>
              <option value="7d">Last 7 days</option>
            </Select>
            <Button variant="outline" onClick={() => void load()} disabled={loading}>
              <RefreshCw className={`h-4 w-4 ${loading ? 'animate-spin' : ''}`} />
              Refresh
            </Button>
          </>
        }
      />

      {/* Alerts */}
      {(openCircuits.length > 0 || brokenKeys.length > 0) && (
        <Card className="mb-6 border-amber-500/40 bg-amber-500/5 p-4">
          <div className="flex items-start gap-3">
            <AlertTriangle className="mt-0.5 h-5 w-5 shrink-0 text-amber-500" />
            <div className="space-y-1 text-sm">
              <div className="font-semibold">Needs Attention</div>
              {openCircuits.map((p) => (
                <div key={p.provider_id} className="text-[var(--muted)]">
                  Provider <span className="font-medium text-[var(--fg)]">{p.name}</span> circuit breaker is{' '}
                  <StatusBadge status={p.circuit.state} /> ({p.circuit.consecutive_failures} consecutive failures)
                </div>
              ))}
              {brokenKeys.slice(0, 5).map(({ provider, key }) => (
                <div key={key.id} className="text-[var(--muted)]">
                  Key <span className="font-mono text-[var(--fg)]">{key.alias || key.key_hint}</span> on{' '}
                  <span className="font-medium text-[var(--fg)]">{provider}</span> is{' '}
                  <StatusBadge status={key.status} /> {key.status_reason ? `— ${key.status_reason}` : ''}
                </div>
              ))}
            </div>
          </div>
        </Card>
      )}

      {/* KPI Grid */}
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
        <KpiCard
          icon={<Activity className="h-4 w-4 text-blue-500" />}
          label="Total Requests"
          value={fmtNumber(totals?.requests)}
          sub={`${fmtNumber(totals?.failovered ?? 0)} failovered`}
        />
        <KpiCard
          icon={<CheckCircle2 className="h-4 w-4 text-emerald-500" />}
          label="Success Rate"
          value={successRate === '—' ? '—' : `${successRate}%`}
          sub={`${fmtNumber(totals?.ok)} ok / ${fmtNumber((totals?.requests ?? 0) - (totals?.ok ?? 0))} err`}
        />
        <KpiCard
          icon={<Clock className="h-4 w-4 text-violet-500" />}
          label="Avg Latency / TTFB"
          value={`${fmtMs(totals?.avg_latency)} / ${fmtMs(totals?.avg_ttfb)}`}
          sub={`Gateway overhead: ${fmtMs(totals?.avg_gateway_overhead)}`}
        />
        <KpiCard
          icon={<Coins className="h-4 w-4 text-amber-500" />}
          label="Tokens & Est. Cost"
          value={fmtNumber(totalTokens)}
          sub={`${fmtNanoUsd(totals?.cost_nano_usd)} · saved ${fmtNanoUsd(totals?.cache_savings_nano_usd)}`}
        />
      </div>

      {/* Charts + Provider Distribution */}
      <div className="mt-6 grid grid-cols-1 gap-6 lg:grid-cols-3">
        <Card className="p-5 lg:col-span-2">
          <div className="mb-4 flex items-center justify-between">
            <h2 className="text-sm font-semibold">Traffic, Errors & Failovers</h2>
            <Badge tone="info">{range}</Badge>
          </div>
          <div className="h-64 w-full">
            {chartData.length === 0 ? (
              <div className="flex h-full items-center justify-center text-sm text-[var(--muted)]">
                No traffic recorded in this time window yet.
              </div>
            ) : (
              <ResponsiveContainer width="100%" height="100%">
                <AreaChart data={chartData}>
                  <CartesianGrid strokeDasharray="3 3" stroke="var(--border)" />
                  <XAxis dataKey="label" tick={{ fontSize: 11, fill: 'var(--muted)' }} />
                  <YAxis tick={{ fontSize: 11, fill: 'var(--muted)' }} />
                  <Tooltip
                    contentStyle={{
                      backgroundColor: 'var(--surface)',
                      border: '1px solid var(--border)',
                      borderRadius: '8px',
                      fontSize: '12px',
                    }}
                  />
                  <Area type="monotone" dataKey="requests" stroke="#3b82f6" fill="#3b82f6" fillOpacity={0.18} name="Requests" />
                  <Area type="monotone" dataKey="failovers" stroke="#f59e0b" fill="#f59e0b" fillOpacity={0.2} name="Failovers" />
                  <Area type="monotone" dataKey="errors" stroke="#ef4444" fill="#ef4444" fillOpacity={0.2} name="Errors" />
                </AreaChart>
              </ResponsiveContainer>
            )}
          </div>
        </Card>

        <Card className="p-5">
          <div className="mb-4 flex items-center justify-between">
            <h2 className="text-sm font-semibold">Provider Distribution</h2>
            <Zap className="h-4 w-4 text-[var(--muted)]" />
          </div>
          <div className="space-y-3">
            {(stats?.by_provider ?? []).length === 0 ? (
              <p className="text-sm text-[var(--muted)]">No provider traffic yet.</p>
            ) : (
              stats!.by_provider.map((row) => {
                const name = providerMap.get(row.provider_id)?.name ?? `Provider #${row.provider_id}`;
                const pct = totals?.requests ? Math.round((row.requests / totals.requests) * 100) : 0;
                return (
                  <div key={row.provider_id} className="space-y-1">
                    <div className="flex items-center justify-between text-xs">
                      <span className="font-medium">{name}</span>
                      <span className="text-[var(--muted)]">
                        {fmtNumber(row.requests)} req ({pct}%) · TTFB {fmtMs(row.avg_ttfb)}
                      </span>
                    </div>
                    <div className="h-2 overflow-hidden rounded-full bg-[var(--surface-2)]">
                      <div className="h-full rounded-full bg-[var(--accent)]" style={{ width: `${pct}%` }} />
                    </div>
                  </div>
                );
              })
            )}
          </div>
        </Card>
      </div>

      {/* Key Health Matrix */}
      <Card className="mt-6 p-5">
        <div className="mb-4 flex items-center justify-between">
          <h2 className="text-sm font-semibold">Provider & Key Pool Health Matrix</h2>
          <ShieldAlert className="h-4 w-4 text-[var(--muted)]" />
        </div>
        {providers.length === 0 ? (
          <p className="text-sm text-[var(--muted)]">No providers configured yet. Go to Providers to add one.</p>
        ) : (
          <div className="grid grid-cols-1 gap-3 md:grid-cols-2 xl:grid-cols-3">
            {providers.map((p) => (
              <div key={p.id} className="rounded-lg border border-[var(--border)] bg-[var(--bg)] p-3.5">
                <div className="flex items-center justify-between gap-2">
                  <span className="font-medium text-sm truncate">{p.name}</span>
                  <div className="flex items-center gap-1.5">
                    <StatusBadge status={p.enabled ? (p.circuit?.state ?? 'closed') : 'disabled'} />
                  </div>
                </div>
                <div className="mt-2 flex flex-wrap gap-1.5">
                  {p.keys.length === 0 ? (
                    <span className="text-xs text-[var(--muted)]">No keys</span>
                  ) : (
                    p.keys.map((k) => (
                      <span
                        key={k.id}
                        title={`${k.alias || k.key_hint}: ${k.status}${k.status_reason ? ` (${k.status_reason})` : ''}`}
                        className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 font-mono text-[11px] border ${
                          k.status === 'active'
                            ? 'border-emerald-500/30 bg-emerald-500/10 text-emerald-600 dark:text-emerald-400'
                            : k.status === 'rate_limited'
                              ? 'border-amber-500/30 bg-amber-500/10 text-amber-600 dark:text-amber-400'
                              : k.status === 'disabled'
                                ? 'border-[var(--border)] bg-[var(--surface-2)] text-[var(--muted)]'
                                : 'border-red-500/30 bg-red-500/10 text-red-600 dark:text-red-400'
                        }`}
                      >
                        {k.alias || k.key_hint}
                      </span>
                    ))
                  )}
                </div>
              </div>
            ))}
          </div>
        )}
      </Card>
    </div>
  );
}

function KpiCard({
  icon,
  label,
  value,
  sub,
}: {
  icon: React.ReactNode;
  label: string;
  value: string;
  sub: string;
}) {
  return (
    <Card className="p-4">
      <div className="flex items-center justify-between text-xs font-medium text-[var(--muted)]">
        <span>{label}</span>
        {icon}
      </div>
      <div className="mt-2 text-2xl font-semibold tracking-tight">{value}</div>
      <div className="mt-1 text-xs text-[var(--muted)]">{sub}</div>
    </Card>
  );
}
