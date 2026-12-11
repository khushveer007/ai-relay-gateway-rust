import { Button } from '@heroui/react';
import { RefreshCw } from 'lucide-react';
import { useState } from 'react';
import {
  ConsoleChart, ConsoleMetric, ConsoleTimeChart, RankedBars, costSeries, formatShare,
  hoursLabel, milliseconds, monitoringRanges, nanoUsd,
} from '@/components/console-chart';
import { ConsoleDataRegion, ConsoleFeedback, ConsolePageHeader, ConsoleSelect } from '@/components/console-ui';
import type { ProviderDTO, StatsDTO } from '@/lib/api';
import { useMonitoringRead } from '@/lib/use-monitoring-read';

function count(value: number | null | undefined) {
  return value == null ? 'Unavailable' : value.toLocaleString();
}

export function AnalyticsPage() {
  const [range, setRange] = useState('24h');
  const { data: stats, failed: statsFailed, reload: loadStats } =
    useMonitoringRead<StatsDTO>(`/stats?range=${range}`);
  const { data: providerResult, failed: providersFailed, reload: loadProviders } =
    useMonitoringRead<{ providers: ProviderDTO[] }>('/providers');

  const requestedHours = monitoringRanges.find((option) => option.value === range)?.hours ?? 24;
  const hours = stats?.hours ?? requestedHours;
  const displayedRange = `Last ${hoursLabel(hours)}`;
  const staleRange = stats !== null && hours !== requestedHours;
  const totals = stats?.totals;
  const spend = totals?.cost_nano_usd;
  const savings = totals?.cache_savings_nano_usd;
  const savingsShare = spend != null && savings != null && spend + savings > 0
    ? formatShare(savings / (spend + savings) * 100)
    : null;
  const series = stats ? [...stats.series].sort((left, right) => left.bucket - right.bucket) : [];
  const modelSpend = stats?.by_model.some((model) => model.cost_nano_usd > 0) ?? false;
  const modelRows = stats?.by_model.map((model) => ({
    ...model, id: model.model, name: model.model, value: modelSpend ? model.cost_nano_usd : model.requests, share: 0,
  })).sort((left, right) => right.value - left.value || left.name.localeCompare(right.name)) ?? [];

  const providers = providerResult?.providers ?? [];
  const providerNames = new Map(providers.map((provider) => [provider.id, provider.name]));
  const keyNames = new Map(providers.flatMap((provider) => provider.keys.map((key) => [key.id, key.alias || key.key_hint])));
  const providerSpend = stats?.by_provider.some((provider) => provider.cost_nano_usd > 0) ?? false;
  const providerValue = (provider: StatsDTO['by_provider'][number]) =>
    providerSpend ? provider.cost_nano_usd : provider.requests;
  const providerTotal = stats?.by_provider.reduce((sum, provider) => sum + providerValue(provider), 0) ?? 0;
  const providerRows = stats?.by_provider.map((provider) => ({
    ...provider,
    id: provider.provider_id,
    name: providerNames.get(provider.provider_id) || `Provider #${provider.provider_id}`,
    value: providerValue(provider),
    share: providerTotal > 0 ? providerValue(provider) / providerTotal * 100 : 0,
  })).sort((left, right) => right.value - left.value || left.name.localeCompare(right.name) || left.id - right.id) ?? [];
  const chartMessage = (empty: string) => stats ? empty : statsFailed
    ? 'Analytics statistics unavailable.'
    : 'Loading analytics statistics…';

  return (
    <div className="min-w-0">
      <ConsolePageHeader
        title="Analytics & Cost"
        actions={
          <>
            <div className="min-w-40">
              <ConsoleSelect label="Time range" value={range} onChange={setRange} options={[...monitoringRanges]} />
            </div>
            <Button className="min-h-11 self-end" variant="outline" onPress={() => {
              void loadStats();
              void loadProviders();
            }}>
              <RefreshCw aria-hidden="true" className="size-4" /> Refresh analytics
            </Button>
          </>
        }
      />
      <div className="space-y-5">
        <section className="space-y-3" aria-labelledby="analytics-metrics">
          <h2 className="font-semibold text-foreground" id="analytics-metrics">Metrics · {displayedRange}</h2>
          {statsFailed ? (
            <ConsoleFeedback state={stats ? 'stale' : 'error'} title="Could not load analytics statistics."
              description={stats ? `Showing data for the last ${hoursLabel(hours)}.` : undefined}
              onRetry={() => void loadStats()} retryLabel="Retry statistics" />
          ) : !stats || staleRange ? (
            <ConsoleFeedback state="loading" title={`Loading statistics for the last ${hoursLabel(requestedHours)}…`}
              description={staleRange ? `Showing data for the last ${hoursLabel(hours)}.` : undefined} />
          ) : null}
          {totals ? (
            <dl className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-6">
              <ConsoleMetric label="Estimated spend" value={nanoUsd(spend)} detail={`${count(totals.requests)} requests`} />
              <ConsoleMetric label="30-day spend estimate" value={nanoUsd(spend == null ? null : spend / hours * 720)} />
              <ConsoleMetric label="Cost per 1,000 requests"
                value={nanoUsd(spend == null || totals.requests === 0 ? null : spend / totals.requests * 1_000)} />
              <ConsoleMetric label="Cache read savings" value={nanoUsd(savings)} detail={savingsShare ? `${savingsShare} of spend before savings` : undefined} />
              <ConsoleMetric label="Input tokens" value={count(totals.input_tokens)}
                detail={`${count(totals.output_tokens)} output · ${count(totals.cache_tokens)} cache read`} />
              <ConsoleMetric label="Average TTFB" value={milliseconds(totals.avg_ttfb)} detail={`Total latency ${milliseconds(totals.avg_latency)}`} />
            </dl>
          ) : null}
        </section>

        <div className="grid min-w-0 gap-5 xl:grid-cols-2">
          <ConsoleTimeChart
            title="Estimated spend and cache read savings" rows={series} series={costSeries} hours={hours}
            unit="USD" format={nanoUsd} emptyMessage={chartMessage('No spend or savings samples in this time range.')}
          />
          <ConsoleTimeChart
            title="Latency and TTFB" rows={series} hours={hours} unit="Milliseconds" format={milliseconds}
            series={[{ key: 'avg_latency', label: 'Average total latency (ms)' }, { key: 'avg_ttfb', label: 'Average TTFB (ms)' }]}
            emptyMessage={chartMessage('No latency samples in this time range.')}
          />
        </div>
        <ConsoleTimeChart
          title="Token consumption" rows={series} hours={hours} unit="Tokens" format={count}
          series={[{ key: 'input_tokens', label: 'Input tokens' }, { key: 'output_tokens', label: 'Output tokens' }, { key: 'cache_tokens', label: 'Cache read tokens' }]}
          emptyMessage={chartMessage('No token usage in this time range.')}
        />
        {providersFailed ? (
          <ConsoleFeedback state={providerResult ? 'stale' : 'partial'}
            title={providerResult ? 'Showing the last loaded provider and key names.' : 'Could not load provider and key names.'}
            description={providerResult ? undefined : 'Showing provider and key IDs where available.'}
            onRetry={() => void loadProviders()} retryLabel="Retry providers" />
        ) : !providerResult ? <ConsoleFeedback state="loading" title="Loading provider and key names…" /> : null}
        <div className="grid min-w-0 gap-5 xl:grid-cols-2">
          <ConsoleChart
            title="Model breakdown"
            description={`${displayedRange}. ${modelSpend ? 'Estimated spend (USD).' : 'Showing request counts when model spend is unavailable.'}`}
            rows={modelRows}
            columns={[
              { key: 'model', label: 'Model', render: (row) => row.name },
              { key: 'requests', label: 'Requests', render: (row) => count(row.requests) },
              { key: 'tokens', label: 'Input and output tokens', render: (row) => count(row.input_tokens + row.output_tokens) },
              { key: 'spend', label: 'Estimated spend (USD)', render: (row) => nanoUsd(row.cost_nano_usd) },
            ]}
            rowKey={(row) => row.id}
            chart={<RankedBars rows={modelRows} formatValue={modelSpend ? nanoUsd : count} />}
            emptyMessage={chartMessage('No model usage in this time range.')}
          />
          <ConsoleChart
            title="Provider breakdown"
            description={`${displayedRange}. ${providerSpend ? 'Estimated spend (USD) and share of provider spend.' : 'Showing request counts and share of provider requests when spend is unavailable.'}`}
            rows={providerRows}
            columns={[
              { key: 'provider', label: 'Provider', render: (row) => row.name },
              { key: 'requests', label: 'Requests', render: (row) => count(row.requests) },
              { key: 'ok', label: 'Successful requests', render: (row) => count(row.ok) },
              { key: 'spend', label: 'Estimated spend (USD)', render: (row) => nanoUsd(row.cost_nano_usd) },
              { key: 'share', label: providerSpend ? 'Spend share' : 'Request share', render: (row) => formatShare(row.share) },
              { key: 'ttfb', label: 'Average TTFB (ms)', render: (row) => milliseconds(row.avg_ttfb) },
            ]}
            rowKey={(row) => row.id}
            chart={<RankedBars rows={providerRows} formatValue={providerSpend ? nanoUsd : count} showShare scaleByShare />}
            emptyMessage={chartMessage('No provider traffic in this time range.')}
          />
        </div>

        <div className="grid min-w-0 gap-5 xl:grid-cols-2">
          <section aria-labelledby="analytics-attempts" className="min-w-0 space-y-3">
            <h2 className="font-semibold text-foreground" id="analytics-attempts">Attempt outcomes · {displayedRange}</h2>
            <ConsoleDataRegion
              label="Attempt outcomes" state={stats || statsFailed ? 'ready' : 'loading'}
              rows={stats?.actions ?? []} rowKey={(row) => row.action}
              columns={[
                { key: 'action', label: 'Action', isRowHeader: true, render: (row) => <span className="wrap-anywhere">{row.action || 'Unavailable'}</span> },
                { key: 'count', label: 'Attempts', render: (row) => count(row.count) },
              ]}
              emptyState={{ kind: 'empty', title: chartMessage('No attempt outcomes in this time range.') }}
            />
          </section>
          <section aria-labelledby="analytics-failures" className="min-w-0 space-y-3">
            <h2 className="font-semibold text-foreground" id="analytics-failures">Key failures · {displayedRange}</h2>
            <ConsoleDataRegion
              label="Key failures" state={stats || statsFailed ? 'ready' : 'loading'}
              rows={stats?.key_failures ?? []} rowKey={(row) => `${row.key_id}:${row.action}`}
              columns={[
                { key: 'key', label: 'Key', isRowHeader: true, render: (row) => <span className="wrap-anywhere font-mono">{keyNames.get(row.key_id) || (row.key_id > 0 ? `Key #${row.key_id}` : 'Unavailable')}</span> },
                { key: 'action', label: 'Action', render: (row) => <span className="wrap-anywhere">{row.action || 'Unavailable'}</span> },
                { key: 'count', label: 'Failures', render: (row) => count(row.count) },
              ]}
              emptyState={{ kind: 'empty', title: chartMessage('No key failures in this time range.') }}
            />
          </section>
        </div>
      </div>
    </div>
  );
}
