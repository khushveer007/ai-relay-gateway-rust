import { useEffect, useState } from 'react';
import {
  Bar,
  BarChart,
  CartesianGrid,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from 'recharts';
import { RefreshCw } from 'lucide-react';
import { api, type ProviderDTO, type StatsDTO } from '@/lib/api';
import { fmtBucketLabel, fmtMs, fmtNanoUsd, fmtNumber } from '@/lib/format';
import { Badge, Button, Card, PageHeader, Select, useToast } from '@/components/ui';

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
  const tokenSeries = (stats?.series ?? []).map((pt) => ({
    label: fmtBucketLabel(pt.bucket, stats?.hours ?? 24),
    input: pt.input_tokens,
    output: pt.output_tokens,
  }));

  return (
    <div>
      <PageHeader
        title="Usage Analytics"
        description="Token consumption, cost capture, cache savings, latency separation, and attempt outcome breakdown."
        actions={
          <>
            <Select value={range} onChange={(e) => setRange(e.target.value as '1h' | '24h' | '7d' | '30d')}>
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

      <div className="grid grid-cols-2 gap-4 lg:grid-cols-5">
        <MetricBox label="Input Tokens" value={fmtNumber(stats?.totals.input_tokens)} />
        <MetricBox label="Output Tokens" value={fmtNumber(stats?.totals.output_tokens)} />
        <MetricBox label="Cache Read" value={fmtNumber(stats?.totals.cache_tokens)} />
        <MetricBox label="Estimated Cost" value={fmtNanoUsd(stats?.totals.cost_nano_usd)} />
        <MetricBox label="Cache Savings" value={fmtNanoUsd(stats?.totals.cache_savings_nano_usd)} />
      </div>

      <Card className="mt-6 p-5">
        <h2 className="mb-4 text-sm font-semibold">Token Consumption Over Time</h2>
        <div className="h-64 w-full">
          {tokenSeries.length === 0 ? (
            <div className="flex h-full items-center justify-center text-sm text-[var(--muted)]">
              No token usage recorded in this window.
            </div>
          ) : (
            <ResponsiveContainer width="100%" height="100%">
              <BarChart data={tokenSeries}>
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
                <Bar dataKey="input" fill="#3b82f6" name="Input Tokens" radius={[3, 3, 0, 0]} />
                <Bar dataKey="output" fill="#10b981" name="Output Tokens" radius={[3, 3, 0, 0]} />
              </BarChart>
            </ResponsiveContainer>
          )}
        </div>
      </Card>

      <div className="mt-6 grid grid-cols-1 gap-6 lg:grid-cols-2">
        <Card className="overflow-hidden">
          <div className="border-b border-[var(--border)] px-5 py-3.5 text-sm font-semibold">
            Top Models
          </div>
          <div className="overflow-x-auto">
            <table className="w-full text-left text-xs">
              <thead className="border-b border-[var(--border)] bg-[var(--surface-2)] text-[var(--muted)]">
                <tr>
                  <th className="px-4 py-2.5">Model</th>
                  <th className="px-4 py-2.5 text-right">Requests</th>
                  <th className="px-4 py-2.5 text-right">Tokens</th>
                  <th className="px-4 py-2.5 text-right">Cost</th>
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
          <div className="border-b border-[var(--border)] px-5 py-3.5 text-sm font-semibold">
            Provider Breakdown & Attempt Outcomes
          </div>
          <div className="overflow-x-auto">
            <table className="w-full text-left text-xs">
              <thead className="border-b border-[var(--border)] bg-[var(--surface-2)] text-[var(--muted)]">
                <tr>
                  <th className="px-4 py-2.5">Provider</th>
                  <th className="px-4 py-2.5 text-right">Req / OK</th>
                  <th className="px-4 py-2.5 text-right">Avg TTFB</th>
                  <th className="px-4 py-2.5 text-right">Cost</th>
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

function MetricBox({ label, value }: { label: string; value: string }) {
  return (
    <Card className="p-4">
      <div className="text-xs text-[var(--muted)]">{label}</div>
      <div className="mt-1.5 text-xl font-semibold font-mono">{value}</div>
    </Card>
  );
}
