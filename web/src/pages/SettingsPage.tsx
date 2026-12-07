import { useEffect, useState } from 'react';
import { Save, Shield } from 'lucide-react';
import { api, type AuditLogDTO, type SettingsDTO } from '@/lib/api';
import { fmtDateTime } from '@/lib/format';
import { Badge, Button, Card, Field, Input, PageHeader, useToast } from '@/components/ui';

export function SettingsPage() {
  const { toast } = useToast();
  const [settings, setSettings] = useState<SettingsDTO | null>(null);
  const [audits, setAudits] = useState<AuditLogDTO[]>([]);
  const [saving, setSaving] = useState(false);

  const load = async () => {
    try {
      const [s, a] = await Promise.all([
        api.get<SettingsDTO>('/settings'),
        api.get<{ logs: AuditLogDTO[] }>('/audit-logs?limit=50'),
      ]);
      setSettings(s);
      setAudits(a.logs);
    } catch (e) {
      toast((e as Error).message, 'error');
    }
  };

  useEffect(() => {
    void load();
  }, []);

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!settings) return;
    setSaving(true);
    try {
      await api.put('/settings', settings);
      toast('Saved system settings', 'success');
      await load();
    } catch (err) {
      toast((err as Error).message, 'error');
    } finally {
      setSaving(false);
    }
  };

  return (
    <div>
      <PageHeader
        title="System Settings & Audit Log"
        description="Tune global retry budgets, deadlines, stream idle timeouts, background intervals, and inspect security audit trails."
      />

      {settings && (
        <Card className="mb-6 p-5">
          <form onSubmit={handleSave} className="space-y-4">
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
              <Field label="Log Retention (days)" hint="Rolled-up logs older than this are pruned daily.">
                <Input
                  type="number"
                  min={1}
                  max={365}
                  value={settings.log_retention_days}
                  onChange={(e) =>
                    setSettings({ ...settings, log_retention_days: Number(e.target.value) })
                  }
                />
              </Field>
              <Field label="Max Failover Attempts" hint="Maximum total attempts across keys and providers (1–40).">
                <Input
                  type="number"
                  min={1}
                  max={40}
                  value={settings.max_attempts}
                  onChange={(e) => setSettings({ ...settings, max_attempts: Number(e.target.value) })}
                />
              </Field>
              <Field label="Retry Budget (%)" hint="Caps retries as a fraction of traffic to stop retry storms.">
                <Input
                  type="number"
                  min={5}
                  max={100}
                  value={settings.retry_budget_percent}
                  onChange={(e) =>
                    setSettings({ ...settings, retry_budget_percent: Number(e.target.value) })
                  }
                />
              </Field>
              <Field label="Overall Request Deadline (ms)">
                <Input
                  type="number"
                  min={5000}
                  max={600000}
                  value={settings.request_timeout_ms}
                  onChange={(e) =>
                    setSettings({ ...settings, request_timeout_ms: Number(e.target.value) })
                  }
                />
              </Field>
              <Field label="Default Stream Idle Timeout (ms)">
                <Input
                  type="number"
                  min={5000}
                  max={600000}
                  value={settings.stream_idle_timeout_ms}
                  onChange={(e) =>
                    setSettings({ ...settings, stream_idle_timeout_ms: Number(e.target.value) })
                  }
                />
              </Field>
              <Field label="Retry Base Backoff (ms)">
                <Input
                  type="number"
                  min={20}
                  max={5000}
                  value={settings.retry_base_backoff_ms}
                  onChange={(e) =>
                    setSettings({ ...settings, retry_base_backoff_ms: Number(e.target.value) })
                  }
                />
              </Field>
              <Field label="Balance Refresh Interval (hours)">
                <Input
                  type="number"
                  step="0.5"
                  min={0.5}
                  max={168}
                  value={settings.balance_refresh_hours}
                  onChange={(e) =>
                    setSettings({ ...settings, balance_refresh_hours: Number(e.target.value) })
                  }
                />
              </Field>
              <Field label="Model Cache Refresh (hours)">
                <Input
                  type="number"
                  step="0.5"
                  min={0.5}
                  max={168}
                  value={settings.model_refresh_hours}
                  onChange={(e) =>
                    setSettings({ ...settings, model_refresh_hours: Number(e.target.value) })
                  }
                />
              </Field>
              <Field label="Health Probe Interval (seconds)">
                <Input
                  type="number"
                  min={30}
                  max={86400}
                  value={settings.health_check_interval_s}
                  onChange={(e) =>
                    setSettings({ ...settings, health_check_interval_s: Number(e.target.value) })
                  }
                />
              </Field>
            </div>
            <div className="flex items-center justify-between border-t border-[var(--border)] pt-4">
              <span className="text-xs text-[var(--muted)]">
                Config Version: <strong className="font-mono">#{settings.config_version}</strong>
              </span>
              <Button type="submit" disabled={saving}>
                <Save className="h-4 w-4" />
                {saving ? 'Saving…' : 'Save Settings'}
              </Button>
            </div>
          </form>
        </Card>
      )}

      <Card className="overflow-hidden">
        <div className="flex items-center gap-2 border-b border-[var(--border)] px-5 py-3.5">
          <Shield className="h-4 w-4 text-[var(--accent)]" />
          <h2 className="text-sm font-semibold">Security & Admin Audit Log</h2>
        </div>
        <div className="overflow-x-auto">
          <table className="w-full text-left text-xs">
            <thead className="border-b border-[var(--border)] bg-[var(--surface-2)] text-[var(--muted)]">
              <tr>
                <th className="px-4 py-2.5">Timestamp</th>
                <th className="px-4 py-2.5">Action</th>
                <th className="px-4 py-2.5">IP</th>
                <th className="px-4 py-2.5">Summary</th>
                <th className="px-4 py-2.5">Status</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-[var(--border)]">
              {audits.map((a) => (
                <tr key={a.id}>
                  <td className="px-4 py-2 font-mono whitespace-nowrap">{fmtDateTime(a.ts)}</td>
                  <td className="px-4 py-2 font-mono">{a.action}</td>
                  <td className="px-4 py-2 font-mono text-[var(--muted)]">{a.ip_address ?? '—'}</td>
                  <td className="px-4 py-2">{a.summary}</td>
                  <td className="px-4 py-2">
                    <Badge tone={a.status === 'ok' ? 'success' : 'danger'}>{a.status}</Badge>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </Card>
    </div>
  );
}
