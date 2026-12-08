import { useEffect, useState } from 'react';
import {
  Area,
  AreaChart,
  CartesianGrid,
  Cell,
  Pie,
  PieChart,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from 'recharts';
import {
  Activity,
  AlertTriangle,
  CheckCircle2,
  Clock,
  Coins,
  RefreshCw,
  ShieldAlert,
  TrendingUp,
  Zap,
} from 'lucide-react';
import { api, type HealthDTO, type ProviderDTO, type StatsDTO } from '@/lib/api';
import { fmtBucketLabel, fmtMs, fmtNanoUsd, fmtNumber, fmtUptime } from '@/lib/format';
import { Badge, Button, Card, PageHeader, Select, StatusBadge } from '@/components/ui';

const CHART_COLORS = ['#3b82f6', '#f97316', '#10b981', '#8b5cf6', '#ec4899', '#14b8a6', '#eab308'];

function fmtUsdShort(usd: number): string {
  if (usd === 0) return '$0';
  if (usd < 0.001) return `$${usd.toFixed(5)}`;
  if (usd < 0.1) return `$${usd.toFixed(4)}`;
  if (usd < 10) return `$${usd.toFixed(2)}`;
  return `$${usd.toFixed(0)}`;
}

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
  const hours = stats?.hours ?? 24;
  const successRate =
    totals && totals.requests > 0 ? ((totals.ok / totals.requests) * 100).toFixed(1) : '—';
  const windowCostUsd = (totals?.cost_nano_usd ?? 0) / 1_000_000_000;
  const monthlyProjectedUsd = hours > 0 ? (windowCostUsd / hours) * 24 * 30 : 0;

  const providerMap = new Map(providers.map((p) => [p.id, p]));
  const openCircuits = health?.providers.filter((p) => p.circuit.state !== 'closed') ?? [];
  const brokenKeys = providers.flatMap((p) =>
    p.keys
      .filter((k) => k.status === 'invalid' || k.status === 'exhausted')
      .map((k) => ({ provider: p.name, key: k })),
  );

  const seriesData = (stats?.series ?? []).map((pt) => ({
    label: fmtBucketLabel(pt.bucket, hours),
    requests: pt.requests,
    errors: pt.errors,
    failovers: pt.failovers,
    costUsd: Number(((pt.cost_nano_usd ?? 0) / 1_000_000_000).toFixed(6)),
    savingsUsd: Number(((pt.cache_savings_nano_usd ?? 0) / 1_000_000_000).toFixed(6)),
  }));

  const hasModelCosts = (stats?.by_model ?? []).some((m) => m.cost_nano_usd > 0);
  const modelPieData = (stats?.by_model ?? []).slice(0, 6).map((m) => ({
    name: m.model,
    value: hasModelCosts ? m.cost_nano_usd / 1_000_000_000 : m.requests,
    requests: m.requests,
    costNano: m.cost_nano_usd,
  }));

  return (
    <div>
      <PageHeader
        title="Overview & System Status"
        description={
          health
            ? `v${health.version} · Uptime ${fmtUptime(health.uptime_s)} · ${fmtNumber(health.total_requests_since_boot)} requests since boot`
            : 'Real-time gateway performance, cost estimations, and key health.'
        }
        actions={
          <>
            <Select
              aria-label="Time range"
              value={range}
              onChange={(e) => setRange(e.target.value as '1h' | '24h' | '7d')}
            >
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
        <Card className="mb-5 border-amber-500/40 bg-amber-500/5 p-3.5 sm:p-4">
          <div className="flex items-start gap-3">
            <AlertTriangle className="mt-0.5 h-5 w-5 shrink-0 text-amber-500" />
            <div className="min-w-0 space-y-1 text-xs sm:text-sm">
              <div className="font-semibold">Needs Attention</div>
              {openCircuits.map((p) => (
                <div key={p.provider_id} className="text-[var(--muted)]">
                  Provider <span className="font-medium text-[var(--fg)]">{p.name}</span> circuit breaker is{' '}
                  <StatusBadge status={p.circuit.state} /> ({p.circuit.consecutive_failures} consecutive failures)
                </div>
              ))}
              {brokenKeys.slice(0, 5).map(({ provider, key }) => (
                <div key={key.id} className="text-[var(--muted)] break-words">
                  Key <span className="font-mono text-[var(--fg)]">{key.alias || key.key_hint}</span> on{' '}
                  <span className="font-medium text-[var(--fg)]">{provider}</span> is{' '}
                  <StatusBadge status={key.status} /> {key.status_reason ? `— ${key.status_reason}` : ''}
                </div>
              ))}
            </div>
          </div>
        </Card>
      )}

      {/* KPI Grid: 2x2 on mobile, 4 across on desktop */}
      <div className="grid grid-cols-2 gap-3 sm:gap-4 lg:grid-cols-4">
        <KpiCard
          icon={<Activity className="h-4 w-4 text-blue-500" />}
          label="Requests"
          value={fmtNumber(totals?.requests)}
          sub={`${fmtNumber(totals?.failovered ?? 0)} failovered`}
        />
        <KpiCard
          icon={<CheckCircle2 className="h-4 w-4 text-emerald-500" />}
          label="Success Rate"
          value={successRate === '—' ? '—' : `${successRate}%`}
          sub={`${fmtNumber(totals?.ok)} ok · ${fmtNumber((totals?.requests ?? 0) - (totals?.ok ?? 0))} err`}
        />
        <KpiCard
          icon={<Clock className="h-4 w-4 text-violet-500" />}
          label="Latency / TTFB"
          value={`${fmtMs(totals?.avg_latency)} / ${fmtMs(totals?.avg_ttfb)}`}
          sub={`GW overhead ${fmtMs(totals?.avg_gateway_overhead)}`}
        />
        <KpiCard
          icon={<Coins className="h-4 w-4 text-amber-500" />}
          label={`Est. Cost (${range})`}
          value={fmtNanoUsd(totals?.cost_nano_usd)}
          sub={`~${fmtUsdShort(monthlyProjectedUsd)}/mo · saved ${fmtNanoUsd(totals?.cache_savings_nano_usd)}`}
        />
      </div>

      {/* Charts Row 1: Traffic & Cost Estimation Over Time */}
      <div className="mt-5 grid grid-cols-1 gap-5 lg:grid-cols-2">
        <Card className="p-4 sm:p-5">
          <div className="mb-3 flex items-center justify-between gap-2">
            <h2 className="text-sm font-semibold">Traffic, Failovers &amp; Errors</h2>
            <Badge tone="info">{range}</Badge>
          </div>
          <div className="h-56 sm:h-64 w-full">
            {seriesData.length === 0 ? (
              <div className="flex h-full items-center justify-center text-sm text-[var(--muted)]">
                No traffic recorded in this time window yet.
              </div>
            ) : (
              <ResponsiveContainer width="100%" height="100%">
                <AreaChart data={seriesData} margin={{ top: 4, right: 8, left: -16, bottom: 0 }}>
                  <defs>
                    <linearGradient id="reqFill" x1="0" y1="0" x2="0" y2="1">
                      <stop offset="5%" stopColor="#3b82f6" stopOpacity={0.35} />
                      <stop offset="95%" stopColor="#3b82f6" stopOpacity={0.02} />
                    </linearGradient>
                    <linearGradient id="errFill" x1="0" y1="0" x2="0" y2="1">
                      <stop offset="5%" stopColor="#ef4444" stopOpacity={0.35} />
                      <stop offset="95%" stopColor="#ef4444" stopOpacity={0.02} />
                    </linearGradient>
                  </defs>
                  <CartesianGrid strokeDasharray="3 3" stroke="var(--border)" />
                  <XAxis dataKey="label" tick={{ fontSize: 10, fill: 'var(--muted)' }} minTickGap={24} />
                  <YAxis tick={{ fontSize: 10, fill: 'var(--muted)' }} />
                  <Tooltip
                    contentStyle={{
                      backgroundColor: 'var(--surface)',
                      border: '1px solid var(--border)',
                      borderRadius: '10px',
                      fontSize: '12px',
                    }}
                  />
                  <Area type="monotone" dataKey="requests" stroke="#3b82f6" strokeWidth={2} fill="url(#reqFill)" name="Requests" />
                  <Area type="monotone" dataKey="failovers" stroke="#f59e0b" strokeWidth={1.5} fill="#f59e0b" fillOpacity={0.14} name="Failovers" />
                  <Area type="monotone" dataKey="errors" stroke="#ef4444" strokeWidth={1.5} fill="url(#errFill)" name="Errors" />
                </AreaChart>
              </ResponsiveContainer>
            )}
          </div>
        </Card>

        <Card className="p-4 sm:p-5">
          <div className="mb-3 flex items-center justify-between gap-2">
            <div className="flex items-center gap-1.5">
              <TrendingUp className="h-4 w-4 text-amber-500" />
              <h2 className="text-sm font-semibold">Cost &amp; Cache Savings Over Time</h2>
            </div>
            <Badge tone="success">~{fmtUsdShort(monthlyProjectedUsd)}/mo</Badge>
          </div>
          <div className="h-56 sm:h-64 w-full">
            {seriesData.length === 0 ? (
              <div className="flex h-full items-center justify-center text-sm text-[var(--muted)]">
                Sync model prices &amp; send requests to visualize spend.
              </div>
            ) : (
              <ResponsiveContainer width="100%" height="100%">
                <AreaChart data={seriesData} margin={{ top: 4, right: 8, left: -8, bottom: 0 }}>
                  <defs>
                    <linearGradient id="costFill" x1="0" y1="0" x2="0" y2="1">
                      <stop offset="5%" stopColor="#f97316" stopOpacity={0.35} />
                      <stop offset="95%" stopColor="#f97316" stopOpacity={0.02} />
                    </linearGradient>
                    <linearGradient id="saveFill" x1="0" y1="0" x2="0" y2="1">
                      <stop offset="5%" stopColor="#10b981" stopOpacity={0.35} />
                      <stop offset="95%" stopColor="#10b981" stopOpacity={0.02} />
                    </linearGradient>
                  </defs>
                  <CartesianGrid strokeDasharray="3 3" stroke="var(--border)" />
                  <XAxis dataKey="label" tick={{ fontSize: 10, fill: 'var(--muted)' }} minTickGap={24} />
                  <YAxis tick={{ fontSize: 10, fill: 'var(--muted)' }} tickFormatter={(v) => fmtUsdShort(Number(v))} />
                  <Tooltip
                    formatter={(value: unknown) => [fmtUsdShort(Number(value ?? 0))]}
                    contentStyle={{
                      backgroundColor: 'var(--surface)',
                      border: '1px solid var(--border)',
                      borderRadius: '10px',
                      fontSize: '12px',
                    }}
                  />
                  <Area type="monotone" dataKey="costUsd" stroke="#f97316" strokeWidth={2} fill="url(#costFill)" name="Est. Spend ($)" />
                  <Area type="monotone" dataKey="savingsUsd" stroke="#10b981" strokeWidth={2} fill="url(#saveFill)" name="Cache Savings ($)" />
                </AreaChart>
              </ResponsiveContainer>
            )}
          </div>
        </Card>
      </div>

      {/* Charts Row 2: Model Spend Donut + Provider Traffic */}
      <div className="mt-5 grid grid-cols-1 gap-5 lg:grid-cols-2">
        <Card className="p-4 sm:p-5">
          <div className="mb-3 flex items-center justify-between">
            <h2 className="text-sm font-semibold">
              {hasModelCosts ? 'Spend Share by Model' : 'Traffic Share by Model'}
            </h2>
            <Badge tone="neutral">{hasModelCosts ? 'USD' : 'Requests'}</Badge>
          </div>
          {modelPieData.length === 0 ? (
            <div className="flex h-48 items-center justify-center text-sm text-[var(--muted)]">
              No model usage yet.
            </div>
          ) : (
            <div className="flex flex-col items-center gap-4 sm:flex-row">
              <div className="h-48 w-48 shrink-0">
                <ResponsiveContainer width="100%" height="100%">
                  <PieChart>
                    <Pie
                      data={modelPieData}
                      dataKey="value"
                      nameKey="name"
                      innerRadius={48}
                      outerRadius={78}
                      paddingAngle={2}
                    >
                      {modelPieData.map((_, i) => (
                        <Cell key={i} fill={CHART_COLORS[i % CHART_COLORS.length]} />
                      ))}
                    </Pie>
                    <Tooltip
                      formatter={(val: unknown) => [
                        hasModelCosts ? fmtUsdShort(Number(val ?? 0)) : fmtNumber(Number(val ?? 0)),
                      ]}
                      contentStyle={{
                        backgroundColor: 'var(--surface)',
                        border: '1px solid var(--border)',
                        borderRadius: '10px',
                        fontSize: '12px',
                      }}
                    />
                  </PieChart>
                </ResponsiveContainer>
              </div>
              <div className="w-full min-w-0 flex-1 space-y-2">
                {modelPieData.map((m, i) => (
                  <div key={m.name} className="flex items-center justify-between gap-2 text-xs">
                    <div className="flex min-w-0 items-center gap-2">
                      <span
                        className="h-2.5 w-2.5 shrink-0 rounded-full"
                        style={{ backgroundColor: CHART_COLORS[i % CHART_COLORS.length] }}
                      />
                      <span className="truncate font-mono">{m.name}</span>
                    </div>
                    <span className="shrink-0 font-mono text-[var(--muted)]">
                      {hasModelCosts ? fmtNanoUsd(m.costNano) : `${fmtNumber(m.requests)} req`}
                    </span>
                  </div>
                ))}
              </div>
            </div>
          )}
        </Card>

        <Card className="p-4 sm:p-5">
          <div className="mb-3 flex items-center justify-between">
            <h2 className="text-sm font-semibold">Provider Distribution &amp; Cost</h2>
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
                    <div className="flex flex-wrap items-center justify-between gap-1 text-xs">
                      <span className="font-medium">{name}</span>
                      <span className="font-mono text-[var(--muted)]">
                        {fmtNumber(row.requests)} ({pct}%) · {fmtNanoUsd(row.cost_nano_usd)} · {fmtMs(row.avg_ttfb)}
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
      <Card className="mt-5 p-4 sm:p-5">
        <div className="mb-4 flex items-center justify-between">
          <h2 className="text-sm font-semibold">Provider &amp; Key Pool Health Matrix</h2>
          <ShieldAlert className="h-4 w-4 text-[var(--muted)]" />
        </div>
        {providers.length === 0 ? (
          <p className="text-sm text-[var(--muted)]">No providers configured yet. Go to Providers to add one.</p>
        ) : (
          <div className="grid grid-cols-1 gap-3 md:grid-cols-2 xl:grid-cols-3">
            {providers.map((p) => (
              <div key={p.id} className="rounded-lg border border-[var(--border)] bg-[var(--bg)] p-3.5">
                <div className="flex items-center justify-between gap-2">
                  <span className="truncate text-sm font-medium">{p.name}</span>
                  <StatusBadge status={p.enabled ? (p.circuit?.state ?? 'closed') : 'disabled'} />
                </div>
                <div className="mt-2 flex flex-wrap gap-1.5">
                  {p.keys.length === 0 ? (
                    <span className="text-xs text-[var(--muted)]">No keys</span>
                  ) : (
                    p.keys.map((k) => (
                      <span
                        key={k.id}
                        title={`${k.alias || k.key_hint}: ${k.status}${k.status_reason ? ` (${k.status_reason})` : ''}`}
                        className={`inline-flex items-center gap-1 rounded border px-1.5 py-0.5 font-mono text-[11px] ${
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
    <Card className="p-3.5 sm:p-4">
      <div className="flex items-center justify-between gap-1 text-xs font-medium text-[var(--muted)]">
        <span className="truncate">{label}</span>
        <span className="shrink-0">{icon}</span>
      </div>
      <div className="mt-1.5 text-lg font-semibold tracking-tight sm:text-2xl truncate">{value}</div>
      <div className="mt-1 text-[11px] sm:text-xs text-[var(--muted)] truncate">{sub}</div>
    </Card>
  );
}
