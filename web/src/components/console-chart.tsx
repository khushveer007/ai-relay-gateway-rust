import { Button } from '@heroui/react';
import { useId, useState, type ReactNode } from 'react';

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
  staleMessage,
}: {
  title: string;
  description?: string;
  rows: Row[];
  columns: ConsoleChartColumn<Row>[];
  rowKey: (row: Row) => string | number;
  chart: ReactNode;
  emptyMessage: string;
  staleMessage?: string;
}) {
  const tableId = useId();
  const [showTable, setShowTable] = useState(false);

  return (
    <section className="min-w-0 space-y-3 rounded-xl border border-border bg-surface p-4 text-surface-foreground sm:p-5" aria-label={title}>
      <header className="flex min-w-0 flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <h2 className="break-words text-base font-semibold text-foreground">{title}</h2>
          {description ? <p className="mt-1 text-sm text-foreground/80">{description}</p> : null}
          {staleMessage ? <p className="mt-1 text-sm text-foreground/80">{staleMessage}</p> : null}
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
        <div className="h-64 min-w-0" aria-label={`${title} chart`} role="img">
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
