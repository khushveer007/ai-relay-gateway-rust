import { Button } from '@heroui/react';
import { useId, useState, type ReactNode } from 'react';
import { CartesianGrid, Line, LineChart, ResponsiveContainer, Tooltip, XAxis, YAxis } from 'recharts';
import { fmtBucketLabel, fmtDateTime } from '@/lib/format';
import type { StatsDTO } from '@/lib/api';

export interface ConsoleChartColumn<Row> {
  key: string;
  label: string;
  render: (row: Row) => ReactNode;
}

export function ConsoleChart<Row>({
  title,
  description,
  rows,
  columns,
  rowKey,
  chart,
  emptyMessage,
}: {
  title: string;
  description?: string;
  rows: Row[];
  columns: ConsoleChartColumn<Row>[];
  rowKey: (row: Row) => string | number;
  chart: ReactNode;
  emptyMessage: string;
}) {
  const tableId = useId();
  const [showTable, setShowTable] = useState(false);

  return (
    <section className="min-w-0 space-y-3 rounded-xl border border-border bg-surface p-4 text-surface-foreground sm:p-5" aria-label={title}>
      <header className="flex min-w-0 flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <h2 className="break-words text-base font-semibold text-foreground">{title}</h2>
          {description ? <p className="mt-1 text-sm text-foreground/80">{description}</p> : null}
        </div>
        <Button
          aria-controls={tableId}
          aria-expanded={showTable}
          className="min-h-11"
          onPress={() => setShowTable((visible) => !visible)}
          variant="outline"
        >
          {showTable ? 'Hide chart data' : 'View chart data'}
        </Button>
      </header>

      {rows.length === 0 ? (
        <p className="flex min-h-36 items-center justify-center px-4 text-center text-sm text-foreground/80">{emptyMessage}</p>
      ) : (
        <div className="min-w-0" aria-label={`${title} chart`} role="img">
          {chart}
        </div>
      )}

      <div id={tableId} hidden={!showTable}>
        {showTable && rows.length > 0 ? (
          <div aria-label={`${title} data`} className="min-w-0 overflow-x-auto rounded-lg border border-border focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent" role="region" tabIndex={0}>
            <table className="min-w-full border-collapse text-left text-sm">
              <caption className="sr-only">{title} data</caption>
              <thead className="bg-surface-secondary text-foreground">
                <tr>
                  {columns.map((column) => <th className="whitespace-nowrap px-3 py-2 font-semibold" key={column.key} scope="col">{column.label}</th>)}
                </tr>
              </thead>
              <tbody className="divide-y divide-border">
                {rows.map((row) => (
                  <tr key={rowKey(row)}>
                    {columns.map((column, index) => {
                      const Cell = index === 0 ? 'th' : 'td';
                      return <Cell className="max-w-80 wrap-anywhere px-3 py-2 text-left align-top font-normal tabular-nums text-foreground" key={column.key} scope={index === 0 ? 'row' : undefined}>{column.render(row)}</Cell>;
                    })}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : null}
      </div>
    </section>
  );
}

export const monitoringRanges = [
  { value: '1h', label: 'Last 1 hour', hours: 1 },
  { value: '24h', label: 'Last 24 hours', hours: 24 },
  { value: '7d', label: 'Last 7 days', hours: 168 },
  { value: '30d', label: 'Last 30 days', hours: 720 },
] as const;

export function hoursLabel(hours: number) {
  return `${hours} ${hours === 1 ? 'hour' : 'hours'}`;
}

export function nanoUsd(value: number | null | undefined) {
  if (value == null) return 'Unavailable';
  return new Intl.NumberFormat(undefined, {
    style: 'currency',
    currency: 'USD',
    minimumFractionDigits: 2,
    maximumFractionDigits: 9,
  }).format(value / 1_000_000_000);
}

export function milliseconds(value: number | null | undefined) {
  return value == null ? 'Unavailable' : `${value.toLocaleString(undefined, { maximumFractionDigits: 2 })} ms`;
}

export function ConsoleMetric({ label, value, detail }: { label: string; value: string; detail?: string }) {
  return (
    <div className="min-w-0 rounded-xl border border-border bg-surface p-4 text-surface-foreground">
      <dt className="wrap-anywhere text-sm text-foreground/80">{label}</dt>
      <dd className="mt-1 wrap-anywhere text-xl font-semibold tabular-nums text-foreground">{value}</dd>
      {detail ? <dd className="mt-1 wrap-anywhere text-sm text-foreground/80">{detail}</dd> : null}
    </div>
  );
}

export interface RankedBar {
  id: string | number;
  name: string;
  value: number;
  share: number;
}

export function RankedBars<Row extends RankedBar>({
  rows, formatValue, showShare = false, scaleByShare = false,
}: {
  rows: Row[];
  formatValue: (value: number) => string;
  showShare?: boolean;
  scaleByShare?: boolean;
}) {
  const maximum = rows.reduce((largest, row) => Math.max(largest, row.value), 0);

  return (
    <ul className="space-y-3">
      {rows.map((row) => (
        <li key={row.id} className="min-w-0 space-y-1">
          <div className="flex flex-wrap justify-between gap-x-3 text-sm text-foreground">
            <span className="min-w-0 wrap-anywhere">{row.name}</span>
            <span className="tabular-nums">
              {formatValue(row.value)}{showShare ? ` (${formatShare(row.share)})` : ''}
            </span>
          </div>
          <div className="h-2 rounded-full bg-surface-secondary">
            <div className="h-full rounded-full border-foreground bg-accent" style={{ width: `${scaleByShare ? row.share : maximum > 0 ? (row.value / maximum) * 100 : 0}%`, borderWidth: row.value > 0 ? 1 : 0 }} />
          </div>
        </li>
      ))}
    </ul>
  );
}

export function formatShare(share: number) {
  return `${share.toLocaleString(undefined, { maximumFractionDigits: 2 })}%`;
}

type Bucket = StatsDTO['series'][number];
type Series = { key: Exclude<keyof Bucket, 'bucket'>; label: string };
const strokes = [
  { color: 'var(--accent)', dash: undefined, radius: 3, legend: 'solid' },
  { color: 'color-mix(in oklch, var(--warning) 55%, var(--foreground))', dash: '6 3', radius: 4, legend: 'dashed' },
  { color: 'color-mix(in oklch, var(--danger) 75%, var(--foreground))', dash: '2 3', radius: 2, legend: 'dotted' },
] as const;

export const costSeries: Series[] = [
  { key: 'cost_nano_usd', label: 'Estimated spend (USD)' },
  { key: 'cache_savings_nano_usd', label: 'Cache read savings (USD)' },
];

export function ConsoleTimeChart({
  title, rows, series, hours, unit, format, emptyMessage,
}: {
  title: string;
  rows: Bucket[];
  series: Series[];
  hours: number;
  unit: string;
  format: (value: number | null | undefined) => string;
  emptyMessage: string;
}) {
  const hasSamples = rows.some((row) => series.some(({ key }) => row[key] != null));
  const axis = { fill: 'var(--foreground)', fontSize: 12 };
  const compact = new Intl.NumberFormat(undefined, { notation: 'compact', maximumFractionDigits: 2 });
  const columns: ConsoleChartColumn<Bucket>[] = [
    { key: 'bucket', label: 'Time bucket', render: (row) => <time dateTime={new Date(row.bucket).toISOString()}>{fmtDateTime(row.bucket)}</time> },
    ...series.map(({ key, label }) => ({ key, label, render: (row: Bucket) => format(row[key]) })),
  ];

  return (
    <ConsoleChart
      title={title}
      description={`Last ${hoursLabel(hours)}. ${unit} by time bucket.`}
      rows={rows}
      columns={columns}
      rowKey={(row) => row.bucket}
      emptyMessage={emptyMessage}
      chart={hasSamples ? (
        <>
          <div className="h-64 min-w-0 overflow-hidden">
            <ResponsiveContainer width="100%" height="100%">
              <LineChart data={rows} margin={{ top: 8, right: 12, left: 0, bottom: 4 }}>
                <CartesianGrid stroke="var(--separator)" strokeDasharray="3 3" />
                <XAxis dataKey="bucket" tick={axis} tickFormatter={(value) => fmtBucketLabel(value, hours)} minTickGap={24} />
                <YAxis tick={axis} width={74} tickFormatter={(value: number) => unit === 'USD'
                  ? `$${value > 0 && value < 100_000 ? (value / 1_000_000_000).toExponential(1) : compact.format(value / 1_000_000_000)}`
                  : compact.format(value)} allowDecimals={unit !== 'Counts' && unit !== 'Tokens'} />
                <Tooltip
                  contentStyle={{ backgroundColor: 'var(--overlay)', color: 'var(--overlay-foreground)', borderColor: 'var(--border)', maxWidth: 'min(14rem, 55vw)', whiteSpace: 'normal' }}
                  itemStyle={{ color: 'var(--overlay-foreground)', whiteSpace: 'normal' }}
                  labelFormatter={(value) => fmtDateTime(Number(value))}
                  formatter={(value) => format(Number(value))}
                />
                {series.map(({ key, label }, index) => (
                  <Line key={key} dataKey={key} name={label} stroke={strokes[index].color} strokeDasharray={strokes[index].dash} strokeWidth={2.5}
                    dot={{ r: strokes[index].radius, fill: index === 1 ? 'var(--surface)' : strokes[index].color, strokeWidth: 2 }}
                    connectNulls={false} isAnimationActive={false} />
                ))}
              </LineChart>
            </ResponsiveContainer>
          </div>
          <ul className="flex flex-wrap justify-center gap-x-4 gap-y-1 text-sm text-foreground">
            {series.map(({ key, label }, index) => (
              <li key={key} className="inline-flex items-center gap-2">
                <span className="w-5 border-t-2" style={{ borderColor: strokes[index].color, borderTopStyle: strokes[index].legend }} />
                {label}
              </li>
            ))}
          </ul>
        </>
      ) : <p className="py-6 text-center text-sm text-foreground/80">No measurements in this time range.</p>}
    />
  );
}
