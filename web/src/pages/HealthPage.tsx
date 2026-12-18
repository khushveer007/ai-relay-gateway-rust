import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Activity, RotateCcw } from 'lucide-react';
import { Button, Chip, Surface } from '@heroui/react';
import { ConsoleFeedback, ConsolePageHeader } from '@/components/console-ui';
import { api, type HealthDTO } from '@/lib/api';
import { fmtBytes, fmtMs, fmtNumber, fmtRelative, fmtUptime } from '@/lib/format';

type ProviderHealth = HealthDTO['providers'][number];
type ProviderAction = 'probe' | 'reset';
type ActionResult = { action: ProviderAction; succeeded: boolean; healthy?: boolean; ms?: number; detail: string };

function statusLabel(status: string) {
  return status.replaceAll('_', ' ');
}

export function HealthPage() {
  const [health, setHealth] = useState<HealthDTO | null>(null);
  const [loading, setLoading] = useState(true);
  const [readError, setReadError] = useState('');
  const [actions, setActions] = useState<Record<number, ProviderAction | undefined>>({});
  const [results, setResults] = useState<Record<number, ActionResult | undefined>>({});
  const [actionReadErrors, setActionReadErrors] = useState<Record<number, boolean | undefined>>({});
  const providerHeadings = useRef(new Map<number, HTMLHeadingElement>());
  const resetFocusTargets = useRef(new Map<number, HTMLElement>());
  const pendingActions = useRef(new Set<number>());
  const readSequence = useRef(0);
  const lastSuccessfulRead = useRef(0);

  const readHealth = useCallback(async (providerId?: number) => {
    const sequence = ++readSequence.current;
    if (providerId == null) setLoading(true);
    if (providerId == null) setReadError('');
    try {
      const next = await api.get<HealthDTO>('/health');
      if (sequence >= lastSuccessfulRead.current) {
        lastSuccessfulRead.current = sequence;
        setHealth(next);
        setReadError('');
      }
      if (providerId != null) setActionReadErrors((previous) => ({ ...previous, [providerId]: false }));
      return true;
    } catch (error) {
      const message = error instanceof Error ? error.message : 'Health information could not be read.';
      if (providerId != null) {
        setActionReadErrors((previous) => ({ ...previous, [providerId]: true }));
      } else if (sequence >= lastSuccessfulRead.current) {
        setReadError(message);
      }
      return false;
    } finally {
      if (providerId == null) setLoading(false);
    }
  }, []);

  useEffect(() => {
    void readHealth();
  }, [readHealth]);

  useLayoutEffect(() => {
    for (const [id, target] of resetFocusTargets.current) {
      if (actions[id] || health?.providers.some((provider) => provider.provider_id === id && provider.circuit.state !== 'closed')) continue;
      resetFocusTargets.current.delete(id);
      if (document.activeElement === target || document.activeElement === document.body) {
        providerHeadings.current.get(id)?.focus({ preventScroll: true });
      }
    }
  }, [actions, health]);

  const runAction = async (provider: ProviderHealth, action: ProviderAction) => {
    const { provider_id: id, name } = provider;
    if (pendingActions.current.has(id)) return;
    pendingActions.current.add(id);
    setActions((previous) => ({ ...previous, [id]: action }));
    setResults((previous) => ({ ...previous, [id]: undefined }));
    setActionReadErrors((previous) => ({ ...previous, [id]: false }));
    if (action === 'reset' && document.activeElement instanceof HTMLElement) {
      resetFocusTargets.current.set(id, document.activeElement);
    }

    try {
      if (action === 'probe') {
        const result = await api.post<{ healthy: boolean; ms: number; detail: string }>(`/providers/${id}/health-check`);
        setResults((previous) => ({ ...previous, [id]: { action, succeeded: true, ...result } }));
      } else {
        await api.post(`/providers/${id}/circuit/reset`);
        setResults((previous) => ({ ...previous, [id]: { action, succeeded: true, detail: `Circuit reset for ${name}.` } }));
      }

      await readHealth(id);
    } catch (error) {
      resetFocusTargets.current.delete(id);
      const detail = error instanceof Error ? error.message : 'The provider action failed.';
      setResults((previous) => ({ ...previous, [id]: { action, succeeded: false, detail } }));
    } finally {
      pendingActions.current.delete(id);
      setActions((previous) => ({ ...previous, [id]: undefined }));
    }
  };

  return (
    <div className="min-w-0">
      <ConsolePageHeader
        title="Provider health"
        actions={<Button variant="outline" isDisabled={loading} isPending={loading} onPress={() => void readHealth()}>Refresh health</Button>}
      />

      {loading && !health && <ConsoleFeedback state="loading" title="Loading provider health…" />}
      {readError && <ConsoleFeedback state={health ? 'stale' : 'error'} title="Health information could not be refreshed." description={health ? `Showing the last successful read. ${readError}` : readError} onRetry={() => void readHealth()} retryLabel="Retry health" />}

      {health && (
        <>
          <section aria-label="Gateway status" className="mb-6 grid min-w-0 grid-cols-1 gap-3 sm:grid-cols-2 xl:grid-cols-4">
            <Surface className="rounded-xl border border-border p-4">
              <h2 className="text-sm text-foreground/80">Gateway uptime</h2>
              <p className="mt-1 font-mono text-lg font-semibold">{fmtUptime(health.uptime_s)}</p>
            </Surface>
            <Surface className="rounded-xl border border-border p-4">
              <h2 className="text-sm text-foreground/80">Requests since boot</h2>
              <p className="mt-1 font-mono text-lg font-semibold">{fmtNumber(health.total_requests_since_boot)}</p>
            </Surface>
            <Surface className="rounded-xl border border-border p-4">
              <h2 className="text-sm text-foreground/80">SQLite database size</h2>
              <p className="mt-1 font-mono text-lg font-semibold">{fmtBytes(health.db_size_bytes)}</p>
            </Surface>
            <Surface className="rounded-xl border border-border p-4">
              <h2 className="text-sm text-foreground/80">Stored request logs</h2>
              <p className="mt-1 font-mono text-lg font-semibold">{fmtNumber(health.request_log_rows)}</p>
            </Surface>
          </section>

          <section aria-label="Provider health details" className="space-y-4">
            {!health.providers.length ? (
              <Surface className="rounded-xl border border-border p-8 text-center text-sm text-foreground/80">No providers configured. Add a provider to monitor its health.</Surface>
            ) : health.providers.map((provider) => {
              const id = provider.provider_id;
              const action = actions[id];
              const result = results[id];
              const headingId = `provider-health-${id}`;
              return (
                <Surface key={id} className="@container min-w-0 rounded-xl border border-border p-4 sm:p-5">
                  <div className="flex min-w-0 flex-col gap-4 xl:flex-row xl:items-start xl:justify-between">
                    <div className="min-w-0 flex-1 space-y-3">
                      <div className="flex min-w-0 flex-wrap items-center gap-2">
                        <h2 id={headingId} tabIndex={-1} ref={(element) => {
                          if (element) providerHeadings.current.set(id, element);
                          else providerHeadings.current.delete(id);
                        }} className="max-w-full wrap-anywhere text-lg font-semibold focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent">{provider.name}</h2>
                        <Chip size="sm" variant="soft">{provider.cb_failure_threshold === 0 ? 'Circuit off' : `Circuit ${statusLabel(provider.circuit.state)}`}</Chip>
                        <Chip size="sm" variant="soft" color={provider.enabled ? 'success' : 'default'}>{provider.enabled ? 'Enabled' : 'Disabled'}</Chip>
                        <Chip size="sm" variant="soft" color={provider.health_status === 'healthy' ? 'success' : 'warning'}>Health {statusLabel(provider.health_status)}</Chip>
                      </div>
                      <p className="break-all font-mono text-sm text-foreground/80">{provider.base_url}</p>
                      <dl className="grid min-w-0 gap-x-4 gap-y-2 text-sm sm:grid-cols-2 xl:grid-cols-4">
                        <div><dt className="text-foreground/80">EWMA TTFB</dt><dd className="font-mono">{fmtMs(provider.circuit.ewma_ttfb_ms)}</dd></div>
                        <div><dt className="text-foreground/80">Successes</dt><dd>{fmtNumber(provider.circuit.total_successes)}</dd></div>
                        <div><dt className="text-foreground/80">Failures</dt><dd>{fmtNumber(provider.circuit.total_failures)}</dd></div>
                        <div><dt className="text-foreground/80">Last health check</dt><dd>{fmtRelative(provider.last_health_check_at)}</dd></div>
                      </dl>
                      <div className="flex min-w-0 flex-col gap-3 rounded-lg bg-surface-secondary p-3 @md:flex-row @md:items-center">
                        <div>
                          <h3 className="font-medium">Key availability</h3>
                          <p className="whitespace-nowrap text-sm text-foreground/80">{fmtNumber(provider.keys.active)} active / {fmtNumber(provider.keys.total)} total</p>
                        </div>
                        <dl aria-label="Key counts" className="grid flex-1 grid-cols-2 gap-x-2 gap-y-1 text-sm @lg:grid-cols-4">
                          <div><dt className="text-foreground/80">Active</dt><dd>{fmtNumber(provider.keys.active)}</dd></div>
                          <div><dt className="text-foreground/80">Rate-limited</dt><dd>{fmtNumber(provider.keys.rate_limited)}</dd></div>
                          <div><dt className="text-foreground/80">Exhausted</dt><dd>{fmtNumber(provider.keys.exhausted)}</dd></div>
                          <div><dt className="text-foreground/80">Invalid</dt><dd>{fmtNumber(provider.keys.invalid)}</dd></div>
                          <div><dt className="text-foreground/80">Disabled</dt><dd>{fmtNumber(provider.keys.disabled)}</dd></div>
                          <div><dt className="text-foreground/80">Total</dt><dd>{fmtNumber(provider.keys.total)}</dd></div>
                          <div><dt className="text-foreground/80">In-flight</dt><dd>{fmtNumber(provider.keys.in_flight)}</dd></div>
                        </dl>
                      </div>
                      {(provider.circuit.last_error || provider.last_health_error) && <p className="wrap-anywhere text-sm"><span className="font-medium">Last error:</span> {provider.circuit.last_error || provider.last_health_error}</p>}
                      {result && (
                        <div role="status" aria-live="polite" className="rounded-lg border border-border p-3 text-sm">
                          <p className="font-medium">{result.action === 'probe'
                            ? result.succeeded ? result.healthy ? 'Probe healthy' : 'Probe reported unhealthy' : 'Probe request failed'
                            : result.succeeded ? 'Circuit reset' : 'Circuit reset request failed'}</p>
                          <p className="wrap-anywhere">{result.detail}{result.ms == null ? '' : ` · ${fmtMs(result.ms)}`}</p>
                        </div>
                      )}
                      {actionReadErrors[id] && <ConsoleFeedback state="stale" title="Health readback failed after the action completed." onRetry={() => void readHealth(id)} retryLabel={`Retry health readback for ${provider.name}`} />}
                    </div>
                    <div className="flex shrink-0 flex-wrap gap-2">
                      <Button aria-label={`Probe provider ${provider.name}`} className="[--button-fg:var(--eclipse)]" variant="primary" isDisabled={Boolean(action)} isPending={action === 'probe'} onPress={() => void runAction(provider, 'probe')}>
                        <Activity aria-hidden="true" className="size-4" />{action === 'probe' ? 'Probing provider…' : 'Probe provider'}
                      </Button>
                      {provider.circuit.state !== 'closed' && (
                        <Button aria-label={`Reset circuit for ${provider.name}`} variant="secondary" isDisabled={Boolean(action)} isPending={action === 'reset'} onPress={() => void runAction(provider, 'reset')}>
                          <RotateCcw aria-hidden="true" className="size-4" />{action === 'reset' ? 'Resetting circuit…' : 'Reset circuit'}
                        </Button>
                      )}
                    </div>
                  </div>
                </Surface>
              );
            })}
          </section>
        </>
      )}
    </div>
  );
}
