import { Button } from '@heroui/react';
import { RefreshCw } from 'lucide-react';
import { useState } from 'react';
import { ConsoleChart, ConsoleTimeChart, RankedBars, costSeries, formatShare, hoursLabel, milliseconds,
  monitoringRanges, nanoUsd, type ConsoleChartColumn } from '@/components/console-chart';
import { ConsoleFeedback, ConsoleSelect } from '@/components/console-ui';
import type { ProviderDTO, StatsDTO } from '@/lib/api';
import { useMonitoringRead } from '@/lib/use-monitoring-read';

export function count(value: number | null | undefined) { return value == null ? 'Unavailable' : value.toLocaleString(); }
export function useStatistics(view: 'overview' | 'analytics') {
  const overview = view === 'overview'; const ranges = overview ? monitoringRanges.slice(0, 3) : monitoringRanges;
  const [range, setRange] = useState('24h'); const { data: stats, failed: statsFailed, reload: loadStats } = useMonitoringRead<StatsDTO>(`/stats?range=${range}`);
  const { data: providerResult, failed: providersFailed, reload: loadProviders } = useMonitoringRead<{ providers: ProviderDTO[] }>('/providers');
  const requestedHours = ranges.find((option) => option.value === range)?.hours ?? 24;
  const hours = stats?.hours ?? requestedHours; const staleRange = stats !== null && hours !== requestedHours;
  const totals = stats?.totals;
  const series = stats ? [...stats.series].sort((left, right) => left.bucket - right.bucket) : [];
  const modelSpend = stats?.by_model.some((model) => model.cost_nano_usd > 0) ?? false;
  const modelRows = stats?.by_model.map((model) => ({...model, id: model.model, name: model.model, value: modelSpend ? model.cost_nano_usd : model.requests, share: 0,
  })).sort((left, right) => right.value - left.value || left.name.localeCompare(right.name)) ?? [];
  const providers = providerResult?.providers ?? [];
  const providerNames = new Map(providers.map((provider) => [provider.id, provider.name]));
  const providerSpend = !overview && !!stats?.by_provider.some((provider) => provider.cost_nano_usd > 0);
  const providerValue = (provider: StatsDTO['by_provider'][number]) => providerSpend ? provider.cost_nano_usd : provider.requests;
  const providerTotal = stats?.by_provider.reduce((sum, provider) => sum + providerValue(provider), 0) ?? 0;
  const providerRows = stats?.by_provider.map((provider) => ({
    ...provider, id: provider.provider_id, name: providerNames.get(provider.provider_id) || `Provider #${provider.provider_id}`, value: providerValue(provider),
    share: providerTotal > 0 ? providerValue(provider) / providerTotal * 100 : 0,
  })).sort((left, right) => right.value - left.value || left.name.localeCompare(right.name) || left.id - right.id) ?? [];
  const chartMessage = (empty: string) => stats ? empty : statsFailed ? overview ? 'Overview statistics unavailable.' : 'Analytics statistics unavailable.'
    : `Loading ${view} statistics…`;
  function controls(refresh: () => void) {
    return <>
      <div className="min-w-40"><ConsoleSelect label="Time range" value={range} onChange={setRange} options={ranges} /></div>
      <Button className="min-h-11 self-end" variant="outline" onPress={refresh}><RefreshCw aria-hidden="true" className="size-4" /> Refresh {view}</Button></>;
  }
  const description = stats ? `Showing data for the last ${hoursLabel(hours)}.` : undefined;
  const metrics = <>
    <h2 className="font-semibold text-foreground" id={view + '-metrics'}>Metrics · Last {hoursLabel(hours)}</h2>
    {statsFailed ? (<ConsoleFeedback state={stats ? 'stale' : 'error'} title={`Could not load ${view} statistics.`}
        description={description} onRetry={() => void loadStats()} retryLabel="Retry statistics" />
    ) : !stats || staleRange ? (<ConsoleFeedback state="loading" title={`Loading statistics for the last ${hoursLabel(requestedHours)}…`} description={description} />) : null}
  </>;
  const spendChart = <ConsoleTimeChart title="Estimated spend and cache read savings" rows={series} series={costSeries}
    hours={hours} unit="USD" format={nanoUsd} emptyMessage={chartMessage('No spend or savings samples in this time range.')} />;
  const modelColumns: ConsoleChartColumn<typeof modelRows[number]>[] = [
    { key: 'model', label: 'Model', render: (row) => row.name }, { key: 'requests', label: 'Requests', render: (row) => count(row.requests) },
  ];
  if (!overview) modelColumns.push({ key: 'tokens', label: 'Input and output tokens', render: (row) => count(row.input_tokens + row.output_tokens) });
  modelColumns.push({ key: 'spend', label: 'Estimated spend (USD)', render: (row) => nanoUsd(row.cost_nano_usd) });
  type ProviderColumn = ConsoleChartColumn<typeof providerRows[number]>;
  const share: ProviderColumn = { key: 'share', label: providerSpend ? 'Spend share' : 'Request share', render: (row) => formatShare(row.share) };
  const spend: ProviderColumn = { key: 'spend', label: 'Estimated spend (USD)', render: (row) => nanoUsd(row.cost_nano_usd) };
  const success: ProviderColumn = { key: 'ok', label: 'Successful requests', render: (row) => count(row.ok) };
  const providerDescription = overview ? 'Share of requests attributed to providers.'
    : providerSpend ? 'Estimated spend (USD) and share of provider spend.' : 'Showing request counts and share of provider requests when spend is unavailable.';
  const breakdown = (
    <div className="grid min-w-0 gap-5 xl:grid-cols-2">
      <ConsoleChart title="Model breakdown" rows={modelRows} columns={modelColumns} rowKey={(row) => row.id}
        description={`Last ${hoursLabel(hours)}. ${modelSpend ? 'Estimated spend (USD).' : 'Showing request counts when model spend is unavailable.'}`}
        chart={<RankedBars rows={modelRows} formatValue={modelSpend ? nanoUsd : count} />} emptyMessage={chartMessage('No model usage in this time range.')} />
      <ConsoleChart title={overview ? 'Provider request share' : 'Provider breakdown'} rows={providerRows} rowKey={(row) => row.id}
        description={`Last ${hoursLabel(hours)}. ${providerDescription}`} columns={[
          { key: 'provider', label: 'Provider', render: (row) => row.name }, { key: 'requests', label: 'Requests', render: (row) => count(row.requests) },
          ...(overview ? [share, spend] : [success, spend, share]), { key: 'ttfb', label: 'Average TTFB (ms)', render: (row) => milliseconds(row.avg_ttfb) },
        ]} chart={<RankedBars rows={providerRows} formatValue={providerSpend ? nanoUsd : count} showShare scaleByShare />}
        emptyMessage={chartMessage('No provider traffic in this time range.')} /></div>);
  return { stats, statsFailed, loadStats, providerResult, providers, providersFailed, loadProviders,
    totals, series, hours, chartMessage, controls, metrics, spendChart, breakdown };
}
