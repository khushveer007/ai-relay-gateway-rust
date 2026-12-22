import { ConsoleMetric, ConsoleTimeChart, formatShare, hoursLabel, milliseconds, nanoUsd } from '@/components/console-chart';
import { ConsoleDataRegion, ConsoleFeedback, ConsolePageHeader } from '@/components/console-ui';
import { count, useStatistics } from '@/components/statistics';

export function AnalyticsPage() {
  const { stats, statsFailed, loadStats, providerResult, providers, providersFailed, loadProviders,
    totals, series, hours, chartMessage, controls, metrics, spendChart, breakdown } = useStatistics('analytics');
  const displayedRange = `Last ${hoursLabel(hours)}`;
  const keyNames = new Map(providers.flatMap((provider) => provider.keys.map((key) => [key.id, key.alias || key.key_hint])));
  const spend = totals?.cost_nano_usd; const savings = totals?.cache_savings_nano_usd;
  const savingsShare = spend != null && savings != null && spend + savings > 0 ? formatShare(savings / (spend + savings) * 100) : null;
  return (<div className="min-w-0">
    <ConsolePageHeader title="Analytics & Cost" actions={controls(() => { void loadStats(); void loadProviders(); })} />
    <div className="space-y-5">
      <section className="space-y-3" aria-labelledby="analytics-metrics">
        {metrics}
        {totals ? (<dl className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-6">
          <ConsoleMetric label="Estimated spend" value={nanoUsd(spend)} detail={`${count(totals.requests)} requests`} />
          <ConsoleMetric label="30-day spend estimate" value={nanoUsd(spend == null ? null : spend / hours * 720)} />
          <ConsoleMetric label="Cost per 1,000 requests" value={nanoUsd(spend == null || totals.requests === 0 ? null : spend / totals.requests * 1_000)} />
          <ConsoleMetric label="Cache read savings" value={nanoUsd(savings)} detail={savingsShare ? `${savingsShare} of spend before savings` : undefined} />
          <ConsoleMetric label="Input tokens" value={count(totals.input_tokens)} detail={`${count(totals.output_tokens)} output · ${count(totals.cache_tokens)} cache read`} />
          <ConsoleMetric label="Average TTFB" value={milliseconds(totals.avg_ttfb)} detail={`Total latency ${milliseconds(totals.avg_latency)}`} />
        </dl>) : null}</section>
      <div className="grid min-w-0 gap-5 xl:grid-cols-2">
        {spendChart}
        <ConsoleTimeChart title="Latency and TTFB" rows={series} hours={hours} unit="Milliseconds" format={milliseconds}
          series={[{ key: 'avg_latency', label: 'Average total latency (ms)' }, { key: 'avg_ttfb', label: 'Average TTFB (ms)' }]}
          emptyMessage={chartMessage('No latency samples in this time range.')} /></div>
      <ConsoleTimeChart title="Token consumption" rows={series} hours={hours} unit="Tokens" format={count}
        series={[{ key: 'input_tokens', label: 'Input tokens' }, { key: 'output_tokens', label: 'Output tokens' }, { key: 'cache_tokens', label: 'Cache read tokens' }]}
        emptyMessage={chartMessage('No token usage in this time range.')} />
      {providersFailed ? (<ConsoleFeedback state={providerResult ? 'stale' : 'partial'}
          title={providerResult ? 'Showing the last loaded provider and key names.' : 'Could not load provider and key names.'}
          description={providerResult ? undefined : 'Showing provider and key IDs where available.'} onRetry={() => void loadProviders()} retryLabel="Retry providers" />
      ) : !providerResult ? <ConsoleFeedback state="loading" title="Loading provider and key names…" /> : null}
      {breakdown}
      <div className="grid min-w-0 gap-5 xl:grid-cols-2">
        <section aria-labelledby="analytics-attempts" className="min-w-0 space-y-3">
          <h2 className="font-semibold text-foreground" id="analytics-attempts">Attempt outcomes · {displayedRange}</h2>
          <ConsoleDataRegion label="Attempt outcomes" state={stats || statsFailed ? 'ready' : 'loading'} rows={stats?.actions ?? []} rowKey={(row) => row.action} columns={[
              { key: 'action', label: 'Action', isRowHeader: true, render: (row) => <span className="wrap-anywhere">{row.action || 'Unavailable'}</span> },
              { key: 'count', label: 'Attempts', render: (row) => count(row.count) },
            ]} emptyState={{ kind: 'empty', title: chartMessage('No attempt outcomes in this time range.') }} /></section>
        <section aria-labelledby="analytics-failures" className="min-w-0 space-y-3">
          <h2 className="font-semibold text-foreground" id="analytics-failures">Key failures · {displayedRange}</h2>
          <ConsoleDataRegion label="Key failures" state={stats || statsFailed ? 'ready' : 'loading'}
            rows={stats?.key_failures ?? []} rowKey={(row) => `${row.key_id}:${row.action}`} columns={[
              { key: 'key', label: 'Key', isRowHeader: true, render: (row) => <span className="wrap-anywhere font-mono">
                {keyNames.get(row.key_id) || (row.key_id > 0 ? `Key #${row.key_id}` : 'Unavailable')}</span> },
              { key: 'action', label: 'Action', render: (row) => <span className="wrap-anywhere">{row.action || 'Unavailable'}</span> },
              { key: 'count', label: 'Failures', render: (row) => count(row.count) },
            ]} emptyState={{ kind: 'empty', title: chartMessage('No key failures in this time range.') }} /></section></div></div></div>);
}
