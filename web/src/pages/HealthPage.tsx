import { useEffect, useState } from 'react';
import { Activity, HeartPulse, RefreshCw, RotateCcw } from 'lucide-react';
import { api, type HealthDTO } from '@/lib/api';
import { fmtBytes, fmtMs, fmtNumber, fmtRelative, fmtUptime } from '@/lib/format';
import { Badge, Button, Card, PageHeader, StatusBadge, useToast } from '@/components/ui';

export function HealthPage() {
  const { toast } = useToast();
  const [health, setHealth] = useState<HealthDTO | null>(null);
  const [loading, setLoading] = useState(true);

  const load = async () => {
    setLoading(true);
    try {
      const res = await api.get<HealthDTO>('/health');
      setHealth(res);
    } catch (e) {
      toast((e as Error).message, 'error');
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void load();
  }, []);

  const probeProvider = async (id: number, name: string) => {
    try {
      const res = await api.post<{ healthy: boolean; ms: number; detail: string }>(
        `/providers/${id}/health-check`,
      );
      toast(`${name}: ${res.detail} (${res.ms}ms)`, res.healthy ? 'success' : 'error');
      await load();
    } catch (e) {
      toast((e as Error).message, 'error');
    }
  };

  const resetCircuit = async (id: number, name: string) => {
    try {
      await api.post(`/providers/${id}/circuit/reset`);
      toast(`Reset circuit breaker for ${name}`, 'success');
      await load();
    } catch (e) {
      toast((e as Error).message, 'error');
    }
  };

  return (
    <div>
      <PageHeader
        title="Provider Health & Circuit Breakers"
        description="Monitor live circuit breaker states, EWMA TTFB, in-flight concurrency, and trigger active health probes."
        actions={
          <Button variant="outline" onClick={() => void load()} disabled={loading}>
            <RefreshCw className={`h-4 w-4 ${loading ? 'animate-spin' : ''}`} />
            Refresh
          </Button>
        }
      />

      {health && (
        <div className="mb-6 grid grid-cols-2 gap-4 sm:grid-cols-4">
          <Card className="p-4">
            <div className="text-xs text-[var(--muted)]">Gateway Uptime</div>
            <div className="mt-1 text-lg font-semibold font-mono">{fmtUptime(health.uptime_s)}</div>
          </Card>
          <Card className="p-4">
            <div className="text-xs text-[var(--muted)]">Requests Since Boot</div>
            <div className="mt-1 text-lg font-semibold font-mono">
              {fmtNumber(health.total_requests_since_boot)}
            </div>
          </Card>
          <Card className="p-4">
            <div className="text-xs text-[var(--muted)]">SQLite DB Size</div>
            <div className="mt-1 text-lg font-semibold font-mono">{fmtBytes(health.db_size_bytes)}</div>
          </Card>
          <Card className="p-4">
            <div className="text-xs text-[var(--muted)]">Stored Request Logs</div>
            <div className="mt-1 text-lg font-semibold font-mono">{fmtNumber(health.request_log_rows)}</div>
          </Card>
        </div>
      )}

      <div className="space-y-4">
        {(health?.providers ?? []).length === 0 ? (
          <Card className="p-8 text-center text-sm text-[var(--muted)]">
            <HeartPulse className="mx-auto mb-2 h-8 w-8 opacity-50" />
            No providers configured.
          </Card>
        ) : (
          health!.providers.map((p) => (
            <Card key={p.provider_id} className="p-5">
              <div className="flex flex-wrap items-start justify-between gap-4">
                <div>
                  <div className="flex flex-wrap items-center gap-2">
                    <h3 className="text-base font-semibold">{p.name}</h3>
                    <StatusBadge status={p.health_status} />
                    <StatusBadge status={p.circuit.state} />
                    {p.keys.in_flight > 0 && <Badge tone="info">{p.keys.in_flight} in-flight</Badge>}
                  </div>
                  <div className="mt-1 font-mono text-xs text-[var(--muted)]">{p.base_url}</div>
                  <div className="mt-3 flex flex-wrap gap-4 text-xs text-[var(--muted)]">
                    <span>EWMA TTFB: <strong className="text-[var(--fg)]">{fmtMs(p.circuit.ewma_ttfb_ms)}</strong></span>
                    <span>Successes: <strong className="text-emerald-500">{fmtNumber(p.circuit.total_successes)}</strong></span>
                    <span>Failures: <strong className="text-red-500">{fmtNumber(p.circuit.total_failures)}</strong></span>
                    <span>Last Probe: <strong className="text-[var(--fg)]">{fmtRelative(p.last_health_check_at)}</strong></span>
                  </div>
                  <div className="mt-2 flex flex-wrap gap-2 text-xs">
                    <Badge tone="success">Active: {p.keys.active}</Badge>
                    <Badge tone="warning">Rate-limited: {p.keys.rate_limited}</Badge>
                    <Badge tone="danger">Exhausted: {p.keys.exhausted}</Badge>
                    <Badge tone="danger">Invalid: {p.keys.invalid}</Badge>
                    <Badge tone="neutral">Disabled: {p.keys.disabled}</Badge>
                  </div>
                  {(p.circuit.last_error || p.last_health_error) && (
                    <div className="mt-2 font-mono text-xs text-red-500">
                      Last error: {p.circuit.last_error || p.last_health_error}
                    </div>
                  )}
                </div>
                <div className="flex items-center gap-2">
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => void probeProvider(p.provider_id, p.name)}
                  >
                    <Activity className="h-3.5 w-3.5" />
                    Probe Now
                  </Button>
                  {p.circuit.state !== 'closed' && (
                    <Button
                      variant="outline"
                      size="sm"
                      onClick={() => void resetCircuit(p.provider_id, p.name)}
                    >
                      <RotateCcw className="h-3.5 w-3.5" />
                      Reset Circuit
                    </Button>
                  )}
                </div>
              </div>
            </Card>
          ))
        )}
      </div>
    </div>
  );
}
