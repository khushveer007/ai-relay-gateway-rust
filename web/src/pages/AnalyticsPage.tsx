import { useEffect, useState } from 'react';
import {
  Area,
  AreaChart,
  Bar,
  BarChart,
  CartesianGrid,
  Cell,
  Legend,
  Line,
  LineChart,
  Pie,
  PieChart,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from 'recharts';
import { Coins, RefreshCw, Sparkles, Timer, TrendingUp } from 'lucide-react';
import { api, type ProviderDTO, type StatsDTO } from '@/lib/api';
import { fmtBucketLabel, fmtMs, fmtNanoUsd, fmtNumber } from '@/lib/format';
import { Badge, Button, Card, PageHeader, Select, useToast } from '@/components/ui';

const COLORS = ['#3b82f6', '#f97316', '#10b981', '#8b5cf6', '#ec4899', '#14b8a6', '#eab308'];

function fmtUsd(usd: number): string {
  if (usd === 0) return '$0.00';
  if (usd < 0.001) return `$${usd.toFixed(5)}`;
  if (usd < 0.1) return `$${usd.toFixed(4)}`;
  return `$${usd.toFixed(2)}`;
}

export function AnalyticsPage() {
  const { toast } = useToast();
  const [range, setRange] = useState<'1h' | '24h' | '7d' | '30d'>('24h');
  const [stats, setStats] = useState<StatsDTO | null>(null);
  const [providers, setProviders] = useState<ProviderDTO[]>([]);
  const [loading, setLoading] = useState(true);

  const load = async () => {
    setLoading(true);
    try {
      const [s, p] = await Promise.all([
        api.get<StatsDTO>(`/stats?range=${range}`),
        api.get<{ providers: ProviderDTO[] }>('/providers'),
      ]);
      setStats(s);
      setProviders(p.providers);
    } catch (e) {
      toast((e as Error).message, 'error');
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void load();
  }, [range]);

  const providerMap = new Map(providers.map((p) => [p.id, p.name]));
  const totals = stats?.totals;
  const hours = stats?.hours ?? 24;

  const totalCostUsd = (totals?.cost_nano_usd ?? 0) / 1_000_000_000;
  const totalSavingsUsd = (totals?.cache_savings_nano_usd ?? 0) / 1_000_000_000;
  const projectedMonthlyUsd = hours > 0 ? (totalCostUsd / hours) * 24 * 30 : 0;
  const avgPer1kReqUsd =
    totals && totals.requests > 0 ? (totalCostUsd / totals.requests) * 1000 : 0;
  const grossCostUsd = totalCostUsd + totalSavingsUsd;
  const savingsPct = grossCostUsd > 0 ? Math.round((totalSavingsUsd / grossCostUsd) * 100) : 0;

  const series = (stats?.series ?? []).map((pt) => ({
    label: fmtBucketLabel(pt.bucket, hours),
    input: pt.input_tokens,
    output: pt.output_tokens,
    cache: pt.cache_tokens ?? 0,
    costUsd: Number(((pt.cost_nano_usd ?? 0) / 1_000_000_000).toFixed(6)),
    savingsUsd: Number(((pt.cache_savings_nano_usd ?? 0) / 1_000_000_000).toFixed(6)),
    avgLatency: pt.avg_latency ?? 0,
    avgTtfb: pt.avg_ttfb ?? 0,
  }));

  const modelCostBars = (stats?.by_model ?? [])
    .slice(0, 8)
    .map((m) => ({
      model: m.model.length > 26 ? `${m.model.slice(0, 24)}…` : m.model,
      fullModel: m.model,
      costUsd: Number((m.cost_nano_usd / 1_000_000_000).toFixed(6)),
      requests: m.requests,
    }));

  const providerPie = (stats?.by_provider ?? []).map((p) => ({
    name: providerMap.get(p.provider_id) ?? `Provider #${p.provider_id}`,
    value:
      totalCostUsd > 0 ? Number((p.cost_nano_usd / 1_000_000_000).toFixed(6)) : p.requests,
    costNano: p.cost_nano_usd,
    requests: p.requests,
  }));

  return (
    <div>
      <PageHeader
        title="Usage Analytics & Cost Estimations"
        description="Real-time spend projections, cache read savings, latency trends, token consumption, and model cost attribution."
        actions={
          <>
            <Select
              aria-label="Analytics time range"
              value={range}
              onChange={(e) => setRange(e.target.value as '1h' | '24h' | '7d' | '30d')}
            >
              <option value="1h">Last 1 hour</option>
              <option value="24h">Last 24 hours</option>
              <option value="7d">Last 7 days</option>
              <option value="30d">Last 30 days</option>
            </Select>
            <Button variant="outline" onClick={() => void load()} disabled={loading}>
              <RefreshCw className={`h-4 w-4 ${loading ? 'animate-spin' : ''}`} />
              Refresh
            </Button>
          </>
        }
      />

      {/* Cost Estimation KPI Strip */}
      <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-6">
        <MetricBox
          label={`Spend (${range})`}
          value={fmtNanoUsd(totals?.cost_nano_usd)}
          sub={`${fmtNumber(totals?.requests)} requests`}
        />
        <MetricBox
          label="Monthly Run-Rate"
          value={`${fmtUsd(projectedMonthlyUsd)}/mo`}
          sub="30-day projection"
          accent="text-amber-500"
        />
        <MetricBox
          label="Avg / 1k Req"
          value={fmtUsd(avgPer1kReqUsd)}
          sub="blended cost"
        />
        <MetricBox
          label="Cache Savings"
          value={fmtNanoUsd(totals?.cache_savings_nano_usd)}
          sub={savingsPct > 0 ? `${savingsPct}% saved` : `${fmtNumber(totals?.cache_tokens)} cached`}
          accent="text-emerald-500"
        />
        <MetricBox
          label="Input / Output"
          value={`${fmtNumber(totals?.input_tokens)}`}
          sub={`Out: ${fmtNumber(totals?.output_tokens)}`}
        />
        <MetricBox
          label="Avg TTFB"
          value={fmtMs(totals?.avg_ttfb)}
          sub={`Total: ${fmtMs(totals?.avg_latency)}`}
        />
      </div>

      {/* Row 1: Cost Over Time + Latency/TTFB Trends */}
      <div className="mt-5 grid grid-cols-1 gap-5 lg:grid-cols-2">
        <Card className="p-4 sm:p-5">
          <div className="mb-3 flex items-center justify-between gap-2">
            <div className="flex items-center gap-1.5">
              <Coins className="h-4 w-4 text-amber-500" />
              <h2 className="text-sm font-semibold">Estimated Cost &amp; Cache Savings (USD)</h2>
            </div>
            <Badge tone="warning">{range}</Badge>
          </div>
          <div className="h-60 sm:h-64 w-full">
            {series.length === 0 ? (
              <EmptyChart text="No cost data in this range yet. Sync model prices to capture exact spend." />
            ) : (
              <ResponsiveContainer width="100%" height="100%">
                <AreaChart data={series} margin={{ top: 4, right: 8, left: -8, bottom: 0 }}>
                  <defs>
                    <linearGradient id="aCostGrad" x1="0" y1="0" x2="0" y2="1">
                      <stop offset="5%" stopColor="#f97316" stopOpacity={0.35} />
                      <stop offset="95%" stopColor="#f97316" stopOpacity={0.02} />
                    </linearGradient>
                    <linearGradient id="aSaveGrad" x1="0" y1="0" x2="0" y2="1">
                      <stop offset="5%" stopColor="#10b981" stopOpacity={0.35} />
                      <stop offset="95%" stopColor="#10b981" stopOpacity={0.02} />
                    </linearGradient>
                  </defs>
                  <CartesianGrid strokeDasharray="3 3" stroke="var(--border)" />
                  <XAxis dataKey="label" tick={{ fontSize: 10, fill: 'var(--muted)' }} minTickGap={24} />
                  <YAxis tick={{ fontSize: 10, fill: 'var(--muted)' }} tickFormatter={(v) => fmtUsd(Number(v))} />
                  <Tooltip
                    formatter={(v: unknown) => [fmtUsd(Number(v ?? 0))]}
                    contentStyle={{
                      backgroundColor: 'var(--surface)',
                      border: '1px solid var(--border)',
                      borderRadius: '10px',
                      fontSize: '12px',
                    }}
                  />
                  <Legend wrapperStyle={{ fontSize: '11px' }} />
                  <Area type="monotone" dataKey="costUsd" stroke="#f97316" strokeWidth={2} fill="url(#aCostGrad)" name="Estimated Spend" />
                  <Area type="monotone" dataKey="savingsUsd" stroke="#10b981" strokeWidth={2} fill="url(#aSaveGrad)" name="Cache Read Savings" />
                </AreaChart>
              </ResponsiveContainer>
            )}
          </div>
        </Card>

        <Card className="p-4 sm:p-5">
          <div className="mb-3 flex items-center justify-between gap-2">
            <div className="flex items-center gap-1.5">
              <Timer className="h-4 w-4 text-violet-500" />
              <h2 className="text-sm font-semibold">Latency &amp; Time-to-First-Token (ms)</h2>
            </div>
            <Badge tone="info">Avg ms</Badge>
          </div>
          <div className="h-60 sm:h-64 w-full">
            {series.length === 0 ? (
              <EmptyChart text="No latency samples recorded in this window." />
            ) : (
              <ResponsiveContainer width="100%" height="100%">
                <LineChart data={series} margin={{ top: 4, right: 8, left: -12, bottom: 0 }}>
                  <CartesianGrid strokeDasharray="3 3" stroke="var(--border)" />
                  <XAxis dataKey="label" tick={{ fontSize: 10, fill: 'var(--muted)' }} minTickGap={24} />
                  <YAxis tick={{ fontSize: 10, fill: 'var(--muted)' }} />
                  <Tooltip
                    formatter={(v: unknown) => [fmtMs(Number(v ?? 0))]}
                    contentStyle={{
                      backgroundColor: 'var(--surface)',
                      border: '1px solid var(--border)',
                      borderRadius: '10px',
                      fontSize: '12px',
                    }}
                  />
                  <Legend wrapperStyle={{ fontSize: '11px' }} />
                  <Line type="monotone" dataKey="avgLatency" stroke="#8b5cf6" strokeWidth={2} dot={false} name="Total Latency" />
                  <Line type="monotone" dataKey="avgTtfb" stroke="#3b82f6" strokeWidth={2} dot={false} name="TTFB" />
                </LineChart>
              </ResponsiveContainer>
            )}
          </div>
        </Card>
      </div>

      {/* Row 2: Token Consumption Stacked Bar */}
      <Card className="mt-5 p-4 sm:p-5">
        <div className="mb-3 flex items-center justify-between">
          <div className="flex items-center gap-1.5">
            <Sparkles className="h-4 w-4 text-blue-500" />
            <h2 className="text-sm font-semibold">Token Consumption Breakdown (Input / Output / Cache Read)</h2>
          </div>
        </div>
        <div className="h-60 sm:h-64 w-full">
          {series.length === 0 ? (
            <EmptyChart text="No token usage recorded in this window." />
          ) : (
            <ResponsiveContainer width="100%" height="100%">
              <BarChart data={series} margin={{ top: 4, right: 8, left: -8, bottom: 0 }}>
                <CartesianGrid strokeDasharray="3 3" stroke="var(--border)" />
                <XAxis dataKey="label" tick={{ fontSize: 10, fill: 'var(--muted)' }} minTickGap={24} />
                <YAxis tick={{ fontSize: 10, fill: 'var(--muted)' }} tickFormatter={(v) => fmtNumber(Number(v))} />
                <Tooltip
                  formatter={(v: unknown) => [fmtNumber(Number(v ?? 0))]}
                  contentStyle={{
                    backgroundColor: 'var(--surface)',
                    border: '1px solid var(--border)',
                    borderRadius: '10px',
                    fontSize: '12px',
                  }}
                />
                <Legend wrapperStyle={{ fontSize: '11px' }} />
                <Bar dataKey="input" stackId="tok" fill="#3b82f6" name="Input Tokens" />
                <Bar dataKey="output" stackId="tok" fill="#10b981" name="Output Tokens" />
                <Bar dataKey="cache" stackId="tok" fill="#8b5cf6" name="Cache Read" radius={[3, 3, 0, 0]} />
              </BarChart>
            </ResponsiveContainer>
          )}
        </div>
      </Card>

      {/* Row 3: Cost by Model Bar + Cost by Provider Donut */}
      <div className="mt-5 grid grid-cols-1 gap-5 lg:grid-cols-2">
        <Card className="p-4 sm:p-5">
          <div className="mb-3 flex items-center justify-between">
            <div className="flex items-center gap-1.5">
              <TrendingUp className="h-4 w-4 text-orange-500" />
              <h2 className="text-sm font-semibold">
                {totalCostUsd > 0 ? 'Estimated Spend by Model (USD)' : 'Top Models by Requests'}
              </h2>
            </div>
          </div>
          <div className="h-64 w-full">
            {modelCostBars.length === 0 ? (
              <EmptyChart text="No model data yet." />
            ) : (
              <ResponsiveContainer width="100%" height="100%">
                <BarChart data={modelCostBars} layout="vertical" margin={{ top: 4, right: 16, left: 8, bottom: 0 }}>
                  <CartesianGrid strokeDasharray="3 3" stroke="var(--border)" />
                  <XAxis
                    type="number"
                    tick={{ fontSize: 10, fill: 'var(--muted)' }}
                    tickFormatter={(v) => (totalCostUsd > 0 ? fmtUsd(Number(v)) : fmtNumber(Number(v)))}
                  />
                  <YAxis type="category" dataKey="model" width={115} tick={{ fontSize: 10, fill: 'var(--muted)' }} />
                  <Tooltip
                    formatter={(v: unknown) => [
                      totalCostUsd > 0 ? fmtUsd(Number(v ?? 0)) : fmtNumber(Number(v ?? 0)),
                    ]}
                    contentStyle={{
                      backgroundColor: 'var(--surface)',
                      border: '1px solid var(--border)',
                      borderRadius: '10px',
                      fontSize: '12px',
                    }}
                  />
                  <Bar
                    dataKey={totalCostUsd > 0 ? 'costUsd' : 'requests'}
                    fill="#f97316"
                    radius={[0, 4, 4, 0]}
                    name={totalCostUsd > 0 ? 'Cost ($)' : 'Requests'}
                  />
                </BarChart>
              </ResponsiveContainer>
            )}
          </div>
        </Card>

        <Card className="p-4 sm:p-5">
          <div className="mb-3 flex items-center justify-between">
            <h2 className="text-sm font-semibold">
              {totalCostUsd > 0 ? 'Spend Share by Provider' : 'Request Share by Provider'}
            </h2>
          </div>
          {providerPie.length === 0 ? (
            <EmptyChart text="No provider data yet." />
          ) : (
            <div className="flex flex-col items-center gap-4 sm:flex-row">
              <div className="h-52 w-52 shrink-0">
                <ResponsiveContainer width="100%" height="100%">
                  <PieChart>
                    <Pie
                      data={providerPie}
                      dataKey="value"
                      nameKey="name"
                      innerRadius={50}
                      outerRadius={82}
                      paddingAngle={2}
                    >
                      {providerPie.map((_, i) => (
                        <Cell key={i} fill={COLORS[i % COLORS.length]} />
                      ))}
                    </Pie>
                    <Tooltip
                      formatter={(v: unknown) => [
                        totalCostUsd > 0 ? fmtUsd(Number(v ?? 0)) : fmtNumber(Number(v ?? 0)),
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
              <div className="w-full min-w-0 flex-1 space-y-2.5">
                {providerPie.map((p, i) => (
                  <div key={p.name} className="flex items-center justify-between gap-2 text-xs">
                    <div className="flex min-w-0 items-center gap-2">
                      <span
                        className="h-2.5 w-2.5 shrink-0 rounded-full"
                        style={{ backgroundColor: COLORS[i % COLORS.length] }}
                      />
                      <span className="truncate font-medium">{p.name}</span>
                    </div>
                    <span className="shrink-0 font-mono text-[var(--muted)]">
                      {fmtNanoUsd(p.costNano)} · {fmtNumber(p.requests)} req
                    </span>
                  </div>
                ))}
              </div>
            </div>
          )}
        </Card>
      </div>

      {/* Row 4: Detailed Tables */}
      <div className="mt-5 grid grid-cols-1 gap-5 lg:grid-cols-2">
        <Card className="overflow-hidden">
          <div className="border-b border-[var(--border)] px-4 py-3 text-sm font-semibold sm:px-5">
            Top Models Breakdown
          </div>
          <div className="overflow-x-auto">
            <table className="w-full text-left text-xs">
              <thead className="border-b border-[var(--border)] bg-[var(--surface-2)] text-[var(--muted)]">
                <tr>
                  <th className="px-4 py-2.5">Model</th>
                  <th className="px-4 py-2.5 text-right">Requests</th>
                  <th className="px-4 py-2.5 text-right">Tokens</th>
                  <th className="px-4 py-2.5 text-right">Est. Cost</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[var(--border)]">
                {(stats?.by_model ?? []).length === 0 ? (
                  <tr>
                    <td colSpan={4} className="px-4 py-6 text-center text-[var(--muted)]">
                      No model usage yet.
                    </td>
                  </tr>
                ) : (
                  stats!.by_model.map((m) => (
                    <tr key={m.model}>
                      <td className="px-4 py-2.5 font-mono">{m.model}</td>
                      <td className="px-4 py-2.5 text-right font-mono">{fmtNumber(m.requests)}</td>
                      <td className="px-4 py-2.5 text-right font-mono">
                        {fmtNumber(m.input_tokens + m.output_tokens)}
                      </td>
                      <td className="px-4 py-2.5 text-right font-mono">{fmtNanoUsd(m.cost_nano_usd)}</td>
                    </tr>
                  ))
                )}
              </tbody>
            </table>
          </div>
        </Card>

        <Card className="overflow-hidden">
          <div className="border-b border-[var(--border)] px-4 py-3 text-sm font-semibold sm:px-5">
            Provider Breakdown &amp; Attempt Outcomes
          </div>
          <div className="overflow-x-auto">
            <table className="w-full text-left text-xs">
              <thead className="border-b border-[var(--border)] bg-[var(--surface-2)] text-[var(--muted)]">
                <tr>
                  <th className="px-4 py-2.5">Provider</th>
                  <th className="px-4 py-2.5 text-right">Req / OK</th>
                  <th className="px-4 py-2.5 text-right">Avg TTFB</th>
                  <th className="px-4 py-2.5 text-right">Est. Cost</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[var(--border)]">
                {(stats?.by_provider ?? []).length === 0 ? (
                  <tr>
                    <td colSpan={4} className="px-4 py-6 text-center text-[var(--muted)]">
                      No provider stats yet.
                    </td>
                  </tr>
                ) : (
                  stats!.by_provider.map((p) => (
                    <tr key={p.provider_id}>
                      <td className="px-4 py-2.5 font-medium">
                        {providerMap.get(p.provider_id) ?? `#${p.provider_id}`}
                      </td>
                      <td className="px-4 py-2.5 text-right font-mono">
                        {fmtNumber(p.requests)} / {fmtNumber(p.ok)}
                      </td>
                      <td className="px-4 py-2.5 text-right font-mono">{fmtMs(p.avg_ttfb)}</td>
                      <td className="px-4 py-2.5 text-right font-mono">{fmtNanoUsd(p.cost_nano_usd)}</td>
                    </tr>
                  ))
                )}
              </tbody>
            </table>
          </div>
          {(stats?.actions ?? []).length > 0 && (
            <div className="border-t border-[var(--border)] p-4">
              <div className="mb-2 text-xs font-medium text-[var(--muted)]">Attempt Classification Counts</div>
              <div className="flex flex-wrap gap-2">
                {stats!.actions.map((a) => (
                  <Badge key={a.action} tone={a.action === 'OK' ? 'success' : 'warning'}>
                    {a.action}: {fmtNumber(a.count)}
                  </Badge>
                ))}
              </div>
            </div>
          )}
        </Card>
      </div>
    </div>
  );
}

function MetricBox({
  label,
  value,
  sub,
  accent,
}: {
  label: string;
  value: string;
  sub?: string;
  accent?: string;
}) {
  return (
    <Card className="p-3.5 sm:p-4">
      <div className="truncate text-[11px] sm:text-xs text-[var(--muted)]">{label}</div>
      <div className={`mt-1 text-base sm:text-xl font-semibold font-mono truncate ${accent ?? ''}`}>
        {value}
      </div>
      {sub && <div className="mt-0.5 truncate text-[11px] text-[var(--muted)]">{sub}</div>}
    </Card>
  );
}

function EmptyChart({ text }: { text: string }) {
  return (
    <div className="flex h-full items-center justify-center px-4 text-center text-sm text-[var(--muted)]">
      {text}
    </div>
  );
}
