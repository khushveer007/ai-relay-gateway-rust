import { Alert, Button, Chip, Link } from '@heroui/react';
import { RefreshCw } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import {
  ConsoleChart, ConsoleMetric, ConsoleTimeChart, RankedBars, costSeries, formatShare,
  hoursLabel, milliseconds, monitoringRanges, nanoUsd,
} from '@/components/console-chart';
import { ConsoleFeedback, ConsolePageHeader, ConsoleSelect } from '@/components/console-ui';
import type { HealthDTO, KeyStatus, ProviderDTO, StatsDTO } from '@/lib/api';
import { fmtUptime } from '@/lib/format';
import { useMonitoringRead } from '@/lib/use-monitoring-read';

const rangeOptions = monitoringRanges.slice(0, 3);
const keyColors: Record<KeyStatus, 'success' | 'warning' | 'danger' | 'default'> = {
  active: 'success',
  rate_limited: 'warning',
  exhausted: 'warning',
  invalid: 'danger',
  disabled: 'default',
};

function providerName(provider: ProviderDTO) {
  return provider.name || `Provider #${provider.id}`;
}

function count(value: number | null | undefined) {
  return value == null ? 'Unavailable' : value.toLocaleString();
}

export function OverviewPage({ liveTick }: { liveTick: number }) {
  const [range, setRange] = useState('24h');
  const { data: stats, failed: statsFailed, reload: loadStats } =
    useMonitoringRead<StatsDTO>(`/stats?range=${range}`);
  const { data: health, failed: healthFailed, reload: loadHealth } = useMonitoringRead<HealthDTO>('/health');
  const { data: providerResult, failed: providersFailed, reload: loadProviders } =
    useMonitoringRead<{ providers: ProviderDTO[] }>('/providers');
  const lastTick = useRef(liveTick);
  const needsTrailingRefresh = useRef(false);
  const trailingRefresh = useRef<ReturnType<typeof setTimeout> | null>(null);
  const maximumWait = useRef<ReturnType<typeof setTimeout> | null>(null);

  const refresh = useCallback((afterCurrent = false) => {
    void loadStats(afterCurrent);
    void loadHealth(afterCurrent);
    void loadProviders(afterCurrent);
  }, [loadStats, loadHealth, loadProviders]);

  useEffect(() => () => {
    if (trailingRefresh.current !== null) clearTimeout(trailingRefresh.current);
    if (maximumWait.current !== null) clearTimeout(maximumWait.current);
    trailingRefresh.current = null;
    maximumWait.current = null;
  }, [refresh]);

  useEffect(() => {
    if (lastTick.current !== liveTick) {
      lastTick.current = liveTick;
      needsTrailingRefresh.current = true;
    }
    if (!needsTrailingRefresh.current) return;

    // The event arrives before the 100 ms log flush. Refresh after the last
    // event can persist, and also refresh periodically during sustained traffic.
    if (trailingRefresh.current !== null) clearTimeout(trailingRefresh.current);
    trailingRefresh.current = setTimeout(() => {
      needsTrailingRefresh.current = false;
      trailingRefresh.current = null;
      if (maximumWait.current !== null) clearTimeout(maximumWait.current);
      maximumWait.current = null;
      refresh(true);
    }, 250);
    if (maximumWait.current === null) {
      maximumWait.current = setTimeout(() => {
        maximumWait.current = null;
        refresh(true);
      }, 1_000);
    }
  }, [liveTick, refresh]);

  const requestedHours = rangeOptions.find((option) => option.value === range)?.hours ?? 24;
  const hours = stats?.hours ?? requestedHours;
  const staleRange = stats !== null && hours !== requestedHours;
  const totals = stats?.totals;
  const providers = providerResult?.providers ?? [];
  const providerNames = new Map(providers.map((provider) => [provider.id, providerName(provider)]));
  const openCircuits = health?.providers.filter((provider) => provider.circuit.state !== 'closed') ?? [];
  const problemKeys = providers.flatMap((provider) => provider.keys
    .filter((key) => key.status === 'invalid' || key.status === 'exhausted')
    .map((key) => ({ provider, key })));
  const series = stats ? [...stats.series].sort((left, right) => left.bucket - right.bucket) : [];
  const modelSpend = stats?.by_model.some((model) => model.cost_nano_usd > 0) ?? false;
  const modelRows = stats?.by_model.map((model) => ({
    ...model, id: model.model, name: model.model, value: modelSpend ? model.cost_nano_usd : model.requests, share: 0,
  })).sort((left, right) => right.value - left.value || left.name.localeCompare(right.name)) ?? [];
  const providerRequests = stats?.by_provider.reduce((sum, provider) => sum + provider.requests, 0) ?? 0;
  const providerRows = stats?.by_provider.map((provider) => ({
    ...provider,
    id: provider.provider_id,
    name: providerNames.get(provider.provider_id) ?? `Provider #${provider.provider_id}`,
    value: provider.requests,
    share: providerRequests > 0 ? (provider.requests / providerRequests) * 100 : 0,
  })).sort((left, right) => right.value - left.value || left.name.localeCompare(right.name) || left.id - right.id) ?? [];
  const chartMessage = (empty: string) => stats ? empty : statsFailed
    ? 'Overview statistics unavailable.'
    : 'Loading overview statistics…';

  return (
    <div className="min-w-0">
      <ConsolePageHeader
        title="Overview"
        description={health ? `Gateway v${health.version} · Uptime ${fmtUptime(health.uptime_s)} · ${count(health.total_requests_since_boot)} requests since boot` : undefined}
        actions={
          <>
            <div className="min-w-40">
              <ConsoleSelect label="Time range" value={range} onChange={setRange} options={rangeOptions} />
            </div>
            <Button className="min-h-11 self-end" variant="outline" onPress={() => refresh()}>
              <RefreshCw aria-hidden="true" className="size-4" /> Refresh overview
            </Button>
          </>
        }
      />
      <div className="space-y-5">
        {healthFailed ? (
          <ConsoleFeedback state={health ? 'stale' : 'error'} title={health ? 'Showing the last loaded gateway health.' : 'Could not load gateway health.'}
            onRetry={() => void loadHealth()} retryLabel="Retry health" />
        ) : !health ? <ConsoleFeedback state="loading" title="Loading gateway health…" /> : null}
        {openCircuits.length > 0 || problemKeys.length > 0 ? (
          <Alert status="warning">
            <Alert.Indicator />
            <Alert.Content>
              <Alert.Title>Needs attention</Alert.Title>
              <ul className="list-inside list-disc space-y-1 text-sm">
                  {openCircuits.map((provider) => (
                    <li className="wrap-anywhere" key={provider.provider_id}>
                      {provider.name || `Provider #${provider.provider_id}`} circuit is {provider.circuit.state.replaceAll('_', ' ')} ({count(provider.circuit.consecutive_failures)} consecutive failures).
                    </li>
                  ))}
                  {problemKeys.map(({ provider, key }) => (
                    <li className="wrap-anywhere" key={key.id}>
                      {key.alias || key.key_hint || `Key #${key.id}`} on {providerName(provider)} is {key.status}{key.status_reason ? ` · ${key.status_reason}` : ''}
                    </li>
                  ))}
              </ul>
            </Alert.Content>
          </Alert>
        ) : null}

        <section className="space-y-3" aria-labelledby="overview-metrics">
          <h2 className="font-semibold text-foreground" id="overview-metrics">Metrics · Last {hoursLabel(hours)}</h2>
          {statsFailed ? (
            <ConsoleFeedback state={stats ? 'stale' : 'error'} title="Could not load overview statistics."
              description={stats ? `Showing data for the last ${hoursLabel(hours)}.` : undefined}
              onRetry={() => void loadStats()} retryLabel="Retry statistics" />
          ) : !stats || staleRange ? (
            <ConsoleFeedback state="loading" title={`Loading statistics for the last ${hoursLabel(requestedHours)}…`}
              description={staleRange ? `Showing data for the last ${hoursLabel(hours)}.` : undefined} />
          ) : null}
          {totals ? (
            <dl className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-5">
              <ConsoleMetric label="Requests" value={count(totals.requests)} detail={`${count(totals.failovered)} with failover`} />
              <ConsoleMetric label="Success rate"
                value={totals.requests > 0 ? formatShare((totals.ok / totals.requests) * 100) : 'Unavailable'}
                detail={`${count(totals.ok)} successful · ${count(totals.requests - totals.ok)} failed`} />
              <ConsoleMetric label="Average latency" value={milliseconds(totals.avg_latency)}
                detail={`TTFB ${milliseconds(totals.avg_ttfb)} · Gateway overhead ${milliseconds(totals.avg_gateway_overhead)}`} />
              <ConsoleMetric label="Estimated spend" value={nanoUsd(totals.cost_nano_usd)}
                detail={`Cache read savings ${nanoUsd(totals.cache_savings_nano_usd)}`} />
              <ConsoleMetric label="30-day spend estimate" value={nanoUsd(totals.cost_nano_usd == null ? null : totals.cost_nano_usd / hours * 720)} />
            </dl>
          ) : null}
        </section>

        <ConsoleTimeChart
          title="Traffic, failovers, and errors" rows={series} hours={hours} unit="Counts" format={count}
          series={[{ key: 'requests', label: 'Requests' }, { key: 'failovers', label: 'Failovers' }, { key: 'errors', label: 'Errors' }]}
          emptyMessage={chartMessage('No traffic in this time range. Choose another range or send a request through the gateway.')}
        />
        <ConsoleTimeChart
          title="Estimated spend and cache read savings" rows={series} series={costSeries} hours={hours} unit="USD" format={nanoUsd}
          emptyMessage={chartMessage('No spend or savings samples in this time range.')}
        />
        <div className="grid min-w-0 gap-5 xl:grid-cols-2">
          <ConsoleChart
            title="Model breakdown"
            description={`Last ${hoursLabel(hours)}. ${modelSpend ? 'Estimated spend (USD).' : 'Showing request counts when model spend is unavailable.'}`}
            rows={modelRows}
            columns={[
              { key: 'model', label: 'Model', render: (row) => row.name },
              { key: 'requests', label: 'Requests', render: (row) => count(row.requests) },
              { key: 'spend', label: 'Estimated spend (USD)', render: (row) => nanoUsd(row.cost_nano_usd) },
            ]}
            rowKey={(row) => row.id}
            chart={<RankedBars rows={modelRows} formatValue={modelSpend ? nanoUsd : count} />}
            emptyMessage={chartMessage('No model usage in this time range.')}
          />
          <ConsoleChart
            title="Provider request share"
            description={`Last ${hoursLabel(hours)}. Share of requests attributed to providers.`}
            rows={providerRows}
            columns={[
              { key: 'provider', label: 'Provider', render: (row) => row.name },
              { key: 'requests', label: 'Requests', render: (row) => count(row.requests) },
              { key: 'share', label: 'Request share', render: (row) => formatShare(row.share) },
              { key: 'spend', label: 'Estimated spend (USD)', render: (row) => nanoUsd(row.cost_nano_usd) },
              { key: 'ttfb', label: 'Average TTFB (ms)', render: (row) => milliseconds(row.avg_ttfb) },
            ]}
            rowKey={(row) => row.id}
            chart={<RankedBars rows={providerRows} formatValue={count} showShare scaleByShare />}
            emptyMessage={chartMessage('No provider traffic in this time range.')}
          />
        </div>

        <section className="space-y-3" aria-labelledby="overview-pools">
          <h2 className="font-semibold text-foreground" id="overview-pools">Provider key pools</h2>
          {providersFailed ? (
            <ConsoleFeedback state={providerResult ? 'stale' : 'error'} title={providerResult ? 'Showing the last loaded provider and key status.' : 'Could not load provider and key status.'}
              onRetry={() => void loadProviders()} retryLabel="Retry providers" />
          ) : !providerResult ? <ConsoleFeedback state="loading" title="Loading provider key pools…" /> : null}
          {providerResult && providers.length === 0 ? (
            <p className="text-sm text-foreground/80">No providers configured. <Link href="#/providers">Open Providers</Link></p>
          ) : null}
          <div className="grid min-w-0 gap-3 md:grid-cols-2 xl:grid-cols-3">
            {providers.map((provider) => (
              <section key={provider.id} className="min-w-0 space-y-3 rounded-xl border border-border bg-surface p-4 text-surface-foreground">
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <h3 className="min-w-0 wrap-anywhere font-semibold">{providerName(provider)}</h3>
                  <Chip variant="soft" color={!provider.enabled ? 'default' : provider.cb_failure_threshold <= 0 || provider.circuit?.state === 'closed' ? 'success' : 'warning'}>
                    {!provider.enabled ? 'Disabled' : provider.cb_failure_threshold <= 0 ? 'Circuit off' : provider.circuit ? `Circuit ${provider.circuit.state.replaceAll('_', ' ')}` : 'Circuit unavailable'}
                  </Chip>
                </div>
                {provider.keys.length === 0 ? (
                  <p className="text-sm text-foreground/80">No keys for this provider. <Link href="#/keys">Open API Keys</Link></p>
                ) : (
                  <ul className="space-y-2">
                    {provider.keys.map((key) => (
                      <li key={key.id} className="space-y-1 border-t border-separator pt-2 text-sm">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <span className="min-w-0 wrap-anywhere font-mono">{key.alias || key.key_hint || `Key #${key.id}`}</span>
                          <Chip color={keyColors[key.status]} variant="soft" className="capitalize">{key.status.replaceAll('_', ' ')}</Chip>
                        </div>
                        {key.status_reason ? <p className="wrap-anywhere text-foreground/80">{key.status_reason}</p> : null}
                      </li>
                    ))}
                  </ul>
                )}
              </section>
            ))}
          </div>
        </section>
      </div>
    </div>
  );
}
