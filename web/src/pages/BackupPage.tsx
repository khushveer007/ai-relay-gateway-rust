import { useState } from 'react';
import { Database, Download, Play, Upload } from 'lucide-react';
import { api } from '@/lib/api';
import { Button, Card, PageHeader, useToast } from '@/components/ui';

export function BackupPage() {
  const { toast } = useToast();
  const [restoring, setRestoring] = useState(false);
  const [runningMaint, setRunningMaint] = useState(false);
  const [maintReport, setMaintReport] = useState<string | null>(null);

  const downloadSqlite = () => {
    window.location.href = '/api/admin/backup/sqlite';
  };

  const downloadConfigJson = async () => {
    try {
      const bundle = await api.get<unknown>('/backup/config');
      const blob = new Blob([JSON.stringify(bundle, null, 2)], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `ai-relay-gateway-config-${new Date().toISOString().slice(0, 10)}.json`;
      a.click();
      URL.revokeObjectURL(url);
      toast('Exported configuration JSON bundle', 'success');
    } catch (e) {
      toast((e as Error).message, 'error');
    }
  };

  const handleRestoreFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    if (!confirm('Restoring a JSON bundle replaces all current providers, keys, routes, rules, and gateway keys. Continue?')) {
      e.target.value = '';
      return;
    }
    setRestoring(true);
    try {
      const text = await file.text();
      const parsed = JSON.parse(text);
      const res = await api.post<{ providers: number; routes: number }>('/restore/config', parsed);
      toast(`Restored ${res.providers} providers and ${res.routes} routes!`, 'success');
    } catch (err) {
      toast((err as Error).message, 'error');
    } finally {
      setRestoring(false);
      e.target.value = '';
    }
  };

  const triggerMaintenance = async () => {
    setRunningMaint(true);
    setMaintReport(null);
    try {
      const report = await api.post<Record<string, unknown>>('/maintenance/run');
      setMaintReport(JSON.stringify(report, null, 2));
      toast('Maintenance cycle completed', 'success');
    } catch (err) {
      toast((err as Error).message, 'error');
    } finally {
      setRunningMaint(false);
    }
  };

  return (
    <div>
      <PageHeader
        title="Backup, Restoration & Maintenance"
        description="Create consistent online SQLite backups, export/restore encrypted configuration bundles, and run maintenance."
      />

      <div className="grid grid-cols-1 gap-6 md:grid-cols-2">
        <Card className="p-5 space-y-3">
          <div className="flex items-center gap-2 font-semibold">
            <Database className="h-4 w-4 text-[var(--accent)]" />
            Consistent SQLite Online Backup
          </div>
          <p className="text-sm text-[var(--muted)]">
            Creates an atomic point-in-time snapshot via <code className="font-mono">VACUUM INTO</code> without stopping the gateway or locking live traffic.
          </p>
          <Button onClick={downloadSqlite}>
            <Download className="h-4 w-4" />
            Download .sqlite Backup
          </Button>
        </Card>

        <Card className="p-5 space-y-3">
          <div className="flex items-center gap-2 font-semibold">
            <Upload className="h-4 w-4 text-[var(--accent)]" />
            Portable JSON Config Export / Restore
          </div>
          <p className="text-sm text-[var(--muted)]">
            Exports providers, encrypted API keys, routes, error rules, gateway key hashes, settings, and model prices. Never exposes plaintext keys.
          </p>
          <div className="flex flex-wrap items-center gap-2">
            <Button variant="outline" onClick={() => void downloadConfigJson()}>
              <Download className="h-4 w-4" />
              Export JSON
            </Button>
            <label className="inline-flex h-9 cursor-pointer items-center gap-1.5 rounded-lg border border-[var(--border)] bg-[var(--surface-2)] px-3.5 text-sm font-medium hover:opacity-85">
              <Upload className="h-4 w-4" />
              {restoring ? 'Restoring…' : 'Restore JSON'}
              <input
                type="file"
                accept="application/json"
                className="hidden"
                disabled={restoring}
                onChange={handleRestoreFile}
              />
            </label>
          </div>
        </Card>
      </div>

      <Card className="mt-6 p-5 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 className="text-sm font-semibold">On-Demand Maintenance Cycle</h2>
            <p className="text-xs text-[var(--muted)]">
              Clears expired cooldowns, rechecks due exhausted keys, refreshes stale balances & models, probes provider health, rolls up daily costs, cleans expired logs & sessions, and runs WAL checkpoint.
            </p>
          </div>
          <Button onClick={() => void triggerMaintenance()} disabled={runningMaint}>
            <Play className="h-4 w-4" />
            {runningMaint ? 'Running…' : 'Run Maintenance Now'}
          </Button>
        </div>
        {maintReport && (
          <pre className="overflow-x-auto rounded-lg border border-[var(--border)] bg-[var(--bg)] p-3 font-mono text-xs text-[var(--muted)]">
            {maintReport}
          </pre>
        )}
      </Card>
    </div>
  );
}
