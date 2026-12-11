import { useRef, useState, type ChangeEvent } from 'react';
import { Alert, AlertDialog, Button, Label, Surface } from '@heroui/react';
import { ApiError, api } from '@/lib/api';
import { ConsolePageHeader } from '@/components/console-ui';

type Outcome = { kind: 'success' | 'error'; message: string; detail?: string };
type RestoreFile = { filename: string; bundle: unknown };
type MaintenanceResult = { report: string; completedAt: Date };

function gatewayDetails(error: unknown) {
  return error instanceof ApiError ? `Gateway returned HTTP ${error.status}.` : 'Check the gateway connection.';
}

function OperationFeedback({ outcome }: { outcome: Outcome | null }) {
  if (!outcome) return null;
  if (outcome.kind === 'success') {
    return <p role="status" className="break-words text-sm text-foreground">{outcome.message}</p>;
  }
  return (
    <Alert role="alert" status="danger">
      <Alert.Indicator />
      <Alert.Content>
        <Alert.Title className="break-words text-foreground">{outcome.message}</Alert.Title>
        {outcome.detail ? <Alert.Description className="break-words text-foreground/80">{outcome.detail}</Alert.Description> : null}
      </Alert.Content>
    </Alert>
  );
}

function saveDownload(blob: Blob, filename: string) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = filename;
  link.click();
  window.setTimeout(() => URL.revokeObjectURL(url), 1000);
}

async function downloadSqlite() {
  const { blob, filename } = await api.download('/backup/sqlite');
  saveDownload(blob, filename ?? 'ai-relay-gateway-backup.sqlite');
}

async function exportConfiguration() {
  const bundle = await api.get<unknown>('/backup/config');
  const blob = new Blob([JSON.stringify(bundle, null, 2)], { type: 'application/json' });
  saveDownload(blob, `ai-relay-gateway-config-${new Date().toISOString().slice(0, 10)}.json`);
}

function BackupDownload({ label, pendingLabel, success, failure, action }: {
  label: string;
  pendingLabel: string;
  success: string;
  failure: string;
  action: () => Promise<void>;
}) {
  const inFlight = useRef(false);
  const [pending, setPending] = useState(false);
  const [outcome, setOutcome] = useState<Outcome | null>(null);

  async function download() {
    if (inFlight.current) return;
    inFlight.current = true;
    setPending(true);
    setOutcome(null);
    try {
      await action();
      setOutcome({ kind: 'success', message: success });
    } catch (error) {
      setOutcome({ kind: 'error', message: failure, detail: gatewayDetails(error) });
    } finally {
      inFlight.current = false;
      setPending(false);
    }
  }

  return (
    <div className="space-y-2" aria-busy={pending}>
      <Button variant="outline" isPending={pending} onPress={() => void download()}>
        {pending ? pendingLabel : label}
      </Button>
      {pending ? <span role="status" className="sr-only">{pendingLabel}</span> : null}
      <OperationFeedback outcome={outcome} />
    </div>
  );
}

export function BackupPage() {
  const picker = useRef<HTMLInputElement>(null);
  const keepCurrent = useRef<HTMLButtonElement>(null);
  const pendingFile = useRef<RestoreFile | null>(null);
  const fileRead = useRef(0);
  const restoreInFlight = useRef(false);
  const [reading, setReading] = useState(false);
  const [filename, setFilename] = useState('');
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [restoring, setRestoring] = useState(false);
  const [restoreOutcome, setRestoreOutcome] = useState<Outcome | null>(null);
  const maintenanceInFlight = useRef(false);
  const [runningMaint, setRunningMaint] = useState(false);
  const [maintenance, setMaintenance] = useState<MaintenanceResult | null>(null);
  const [maintOutcome, setMaintOutcome] = useState<Outcome | null>(null);

  function clearSelection() {
    fileRead.current += 1;
    pendingFile.current = null;
    if (picker.current) picker.current.value = '';
    setFilename('');
    setReading(false);
    setConfirmOpen(false);
  }

  async function selectFile(event: ChangeEvent<HTMLInputElement>) {
    if (restoreInFlight.current) return;
    const input = event.currentTarget;
    const file = input.files?.[0];
    const read = ++fileRead.current;
    pendingFile.current = null;
    setFilename(file?.name ?? '');
    setRestoreOutcome(null);
    setConfirmOpen(false);
    setReading(Boolean(file));
    if (!file) return;
    try {
      const bundle: unknown = JSON.parse(await file.text());
      if (read !== fileRead.current) return;
      pendingFile.current = { filename: file.name, bundle };
      input.focus();
      setConfirmOpen(true);
    } catch {
      if (read !== fileRead.current) return;
      clearSelection();
      setRestoreOutcome({ kind: 'error', message: "Couldn't read this configuration JSON. Choose a valid exported bundle." });
    } finally {
      if (read === fileRead.current) setReading(false);
    }
  }

  async function restore() {
    const review = pendingFile.current;
    if (restoreInFlight.current || !review || review.filename !== filename) return;
    restoreInFlight.current = true;
    setRestoring(true);
    setRestoreOutcome(null);
    try {
      const result = await api.post<{ providers: number; routes: number }>('/restore/config', review.bundle);
      setRestoreOutcome({ kind: 'success', message: `Restored ${result.providers} providers and ${result.routes} routes.` });
    } catch (error) {
      setRestoreOutcome({
        kind: 'error',
        message: "The gateway couldn't restore this bundle. Review the error and choose a compatible export or retry.",
        detail: gatewayDetails(error),
      });
    } finally {
      restoreInFlight.current = false;
      setRestoring(false);
      clearSelection();
    }
  }

  async function runMaintenance() {
    if (maintenanceInFlight.current) return;
    maintenanceInFlight.current = true;
    setRunningMaint(true);
    setMaintOutcome(null);
    try {
      const report = await api.post<Record<string, unknown>>('/maintenance/run');
      setMaintenance({ report: JSON.stringify(report, null, 2), completedAt: new Date() });
      setMaintOutcome({ kind: 'success', message: 'Maintenance completed' });
    } catch (error) {
      setMaintOutcome({ kind: 'error', message: "Couldn't run maintenance. Check the gateway response and try again.", detail: gatewayDetails(error) });
    } finally {
      maintenanceInFlight.current = false;
      setRunningMaint(false);
    }
  }

  return (
    <div>
      <ConsolePageHeader title="Backup & Restore" />
      <div className="space-y-5">
        <div className="grid items-start gap-5 md:grid-cols-2">
          <Surface aria-labelledby="sqlite-backup-heading" role="region" className="min-w-0 space-y-3 rounded-xl p-4 sm:p-5">
            <h2 id="sqlite-backup-heading" className="text-lg font-semibold">SQLite backup</h2>
            <p className="text-sm text-foreground/80">Download a point-in-time database snapshot while the gateway is running.</p>
            <BackupDownload label="Download SQLite backup" pendingLabel="Downloading SQLite backup…" success="SQLite backup downloaded." failure="Couldn't download the SQLite backup. Check the gateway response and try again." action={downloadSqlite} />
          </Surface>
          <Surface aria-labelledby="json-backup-heading" role="region" className="min-w-0 space-y-4 rounded-xl p-4 sm:p-5">
            <h2 id="json-backup-heading" className="text-lg font-semibold">Configuration backup</h2>
            <p className="text-sm text-foreground/80">Export or restore an encrypted JSON configuration bundle.</p>
            <BackupDownload label="Export encrypted JSON" pendingLabel="Exporting encrypted JSON…" success="Encrypted JSON exported." failure="Couldn't export the configuration. Check the gateway response and try again." action={exportConfiguration} />
            <div className="min-w-0 space-y-2 border-t border-separator pt-4">
              <Label htmlFor="restore-bundle">Choose JSON bundle</Label>
              <input
                ref={picker}
                id="restore-bundle"
                type="file"
                accept=".json,application/json"
                aria-describedby="restore-selection"
                className="block w-full min-w-0 rounded-lg border border-border bg-field px-2 py-1.5 text-sm text-field-foreground file:mr-2 file:rounded-md file:border-0 file:bg-default file:px-2 file:py-1 file:font-medium file:text-default-foreground focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent"
                disabled={restoring}
                onChange={(event) => void selectFile(event)}
              />
              <p id="restore-selection" className="break-all text-sm text-foreground/80">
                {filename || 'No bundle selected'}
              </p>
              {!filename ? <p className="text-sm text-foreground/80">Choose an exported configuration JSON file to review its restore.</p> : null}
              {reading ? <p role="status" className="text-sm text-foreground/80">Reading JSON bundle…</p> : null}
              <OperationFeedback outcome={restoreOutcome} />
            </div>
          </Surface>
        </div>

        <Surface aria-labelledby="maintenance-heading" role="region" className="min-w-0 space-y-4 rounded-xl p-4 sm:p-5">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <h2 id="maintenance-heading" className="text-lg font-semibold">Maintenance</h2>
            <Button variant="outline" isPending={runningMaint} onPress={() => void runMaintenance()}>
              {runningMaint ? 'Running maintenance…' : 'Run maintenance'}
            </Button>
          </div>
          {runningMaint ? <span role="status" className="sr-only">Running maintenance…</span> : null}
          <OperationFeedback outcome={maintOutcome} />
          <div>
            <h3 id="maintenance-report-heading" className="text-sm font-semibold">Maintenance report</h3>
            {maintenance ? (
              <>
                <p className="mt-1 text-sm text-foreground/80">
                  {maintOutcome?.kind === 'error' ? 'Last successful run' : 'Completed'}{' '}
                  <time dateTime={maintenance.completedAt.toISOString()}>{maintenance.completedAt.toLocaleString()}</time>
                </p>
                <div
                  role="region"
                  aria-labelledby="maintenance-report-heading"
                  tabIndex={0}
                  className="mt-2 max-h-80 overflow-auto rounded-lg bg-surface-secondary p-3 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent"
                >
                  <pre className="whitespace-pre-wrap font-mono text-sm [overflow-wrap:anywhere]">{maintenance.report}</pre>
                </div>
              </>
            ) : <p className="mt-1 text-sm text-foreground/80">Run maintenance to see a report.</p>}
          </div>
        </Surface>
      </div>

      <AlertDialog.Root isOpen={confirmOpen} onOpenChange={(open) => {
        if (!open && !restoreInFlight.current) clearSelection();
      }}>
        <AlertDialog.Backdrop
          isDismissable={false}
          isKeyboardDismissDisabled={restoring}
          onClick={(event) => {
            if (event.target === event.currentTarget) keepCurrent.current?.focus();
          }}
        >
          <AlertDialog.Container>
            <AlertDialog.Dialog className="min-w-0">
              <AlertDialog.Header className="shrink-0">
                <AlertDialog.Icon status="danger" />
                <AlertDialog.Heading>Restore configuration?</AlertDialog.Heading>
              </AlertDialog.Header>
              <AlertDialog.Body className="min-h-0 overflow-y-auto text-foreground/80">
                <p>Restoring this bundle replaces providers, upstream keys, routes, error rules, gateway keys, and model prices. Settings included in the bundle overwrite the current values.</p>
                <p className="mt-3 break-all font-medium text-foreground">{filename}</p>
              </AlertDialog.Body>
              <AlertDialog.Footer className="shrink-0">
                {restoring ? <span role="status" className="sr-only">Restoring configuration…</span> : null}
                <Button ref={keepCurrent} autoFocus isDisabled={restoring} slot="close" variant="tertiary">Keep current configuration</Button>
                <Button className="text-[color:var(--eclipse)]" isPending={restoring} onPress={() => void restore()} variant="danger">
                  {restoring ? 'Restoring configuration…' : 'Restore configuration'}
                </Button>
              </AlertDialog.Footer>
            </AlertDialog.Dialog>
          </AlertDialog.Container>
        </AlertDialog.Backdrop>
      </AlertDialog.Root>
    </div>
  );
}
