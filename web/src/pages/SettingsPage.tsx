import { useCallback, useEffect, useRef, useState } from 'react';
import type { FormEvent } from 'react';
import { Alert, Button, Card, Checkbox, Chip, Description, FieldError, Form, Input, Label, TextField } from '@heroui/react';
import { ConsoleDataRegion, ConsoleFeedback, ConsolePageHeader } from '@/components/console-ui';
import type { ConsoleTableColumn } from '@/components/console-ui';
import { api, type AuditLogDTO, type SettingsDTO } from '@/lib/api';
import { fmtDateTime } from '@/lib/format';

type SettingKey = Exclude<keyof SettingsDTO, 'config_version' | 'keep_retrying_pending_requests'>;
type SettingChanges = Partial<Omit<SettingsDTO, 'config_version'>>;
type FieldText = Partial<Record<SettingKey, string>>;
type ReadStatus = 'loading' | 'ready' | 'error';
type SaveStatus = 'idle' | 'invalid' | 'saving' | 'saved' | 'error';

interface SettingField {
  key: SettingKey;
  label: string;
  unit: string;
  min: number;
  max: number;
  step: number;
  hint?: string;
}

const groups: { label: string; fields: SettingField[] }[] = [
  {
    label: 'Retries',
    fields: [
      { key: 'max_attempts', label: 'Maximum failover attempts', unit: 'attempts', min: 1, max: 40, step: 1 },
      { key: 'retry_budget_percent', label: 'Retry budget', unit: 'percent', min: 0, max: 100, step: 1, hint: '0 disables the retry budget cap' },
      { key: 'retry_base_backoff_ms', label: 'Retry base backoff', unit: 'ms', min: 20, max: 5000, step: 1 },
    ],
  },
  {
    label: 'Timeouts',
    fields: [
      { key: 'request_timeout_ms', label: 'Overall request deadline', unit: 'ms', min: 5000, max: 600000, step: 1 },
      { key: 'stream_idle_timeout_ms', label: 'Default stream idle timeout', unit: 'ms', min: 5000, max: 600000, step: 1 },
    ],
  },
  {
    label: 'Background intervals',
    fields: [
      { key: 'balance_refresh_hours', label: 'Balance refresh interval', unit: 'hours', min: 0.5, max: 168, step: 0.5 },
      { key: 'model_refresh_hours', label: 'Model cache refresh interval', unit: 'hours', min: 0.5, max: 168, step: 0.5 },
      { key: 'health_check_interval_s', label: 'Health probe interval', unit: 'seconds', min: 30, max: 86400, step: 1 },
    ],
  },
  {
    label: 'Logs and retention',
    fields: [
      { key: 'log_retention_days', label: 'Log retention', unit: 'days', min: 1, max: 365, step: 1 },
    ],
  },
];
const fields = groups.flatMap((group) => group.fields);
const range = ({ min, max, unit }: SettingField) => `${min.toLocaleString()}–${max.toLocaleString()} ${unit}`;

function readableAuditText(value: string | null | undefined, mono = false) {
  return <span className={mono ? 'font-mono [overflow-wrap:anywhere]' : 'block min-w-32 [overflow-wrap:anywhere]'}>{value?.trim() ? value : 'Unavailable'}</span>;
}

const auditColumns: ConsoleTableColumn<AuditLogDTO>[] = [
  { key: 'time', label: 'Timestamp', render: (row) => readableAuditText(Number.isFinite(row.ts) ? fmtDateTime(row.ts) : null, true) },
  { key: 'action', label: 'Action', isRowHeader: true, render: (row) => readableAuditText(row.action, true) },
  { key: 'ip', label: 'IP', render: (row) => readableAuditText(row.ip_address, true) },
  { key: 'summary', label: 'Summary', render: (row) => readableAuditText(row.summary) },
  {
    key: 'status',
    label: 'Status',
    render: ({ status }) => status === 'ok' ? <Chip color="success" size="sm" variant="soft">OK</Chip>
      : status === 'error' || status === 'failed' || status === 'denied'
        ? <Chip color="danger" size="sm" variant="soft">{status}</Chip>
        : readableAuditText(status),
  },
];

export function SettingsPage() {
  const [settings, setSettings] = useState<SettingsDTO | null>(null);
  const [settingsStatus, setSettingsStatus] = useState<ReadStatus>('loading');
  const [audits, setAudits] = useState<AuditLogDTO[] | null>(null);
  const [auditStatus, setAuditStatus] = useState<ReadStatus>('loading');
  const [draft, setDraft] = useState<FieldText>({});
  const [keepRetryingPendingDraft, setKeepRetryingPendingDraft] = useState<boolean | undefined>(undefined);
  const [errors, setErrors] = useState<FieldText>({});
  const [saveStatus, setSaveStatus] = useState<SaveStatus>('idle');
  const settingsRequest = useRef<AbortController | null>(null);
  const auditRequest = useRef<AbortController | null>(null);
  const pendingSave = useRef(false);
  const active = useRef(false);

  const readSettings = useCallback(async () => {
    settingsRequest.current?.abort();
    const request = new AbortController();
    settingsRequest.current = request;
    setSettingsStatus('loading');
    try {
      const values = await api.get<SettingsDTO>('/settings', { signal: request.signal });
      if (request.signal.aborted) return;
      setSettings(values);
      setSettingsStatus('ready');
    } catch {
      if (!request.signal.aborted) setSettingsStatus('error');
    }
  }, []);

  const readAudit = useCallback(async () => {
    auditRequest.current?.abort();
    const request = new AbortController();
    auditRequest.current = request;
    setAuditStatus('loading');
    try {
      const result = await api.get<{ logs: AuditLogDTO[] }>('/audit-logs?limit=50', { signal: request.signal });
      if (request.signal.aborted) return;
      setAudits(result.logs);
      setAuditStatus('ready');
    } catch {
      if (!request.signal.aborted) setAuditStatus('error');
    }
  }, []);

  useEffect(() => {
    active.current = true;
    void readSettings();
    void readAudit();
    return () => {
      active.current = false;
      settingsRequest.current?.abort();
      auditRequest.current?.abort();
    };
  }, [readAudit, readSettings]);

  const editField = (key: SettingKey, value: string) => {
    setDraft((current) => ({ ...current, [key]: value }));
    setErrors((current) => ({ ...current, [key]: undefined }));
    if (saveStatus === 'invalid' || saveStatus === 'saved') setSaveStatus('idle');
  };

  const editKeepRetryingPending = (value: boolean) => {
    setKeepRetryingPendingDraft(settings && value === settings.keep_retrying_pending_requests ? undefined : value);
    if (saveStatus === 'invalid' || saveStatus === 'saved') setSaveStatus('idle');
  };

  const save = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!settings || settingsStatus === 'loading' || pendingSave.current) return;

    const form = event.currentTarget;
    const changes: SettingChanges = {};
    const nextErrors: FieldText = {};
    let firstInvalid: SettingKey | undefined;
    for (const field of fields) {
      const text = draft[field.key];
      if (text === undefined) continue;
      const value = Number(text);
      let message: string | undefined;
      if (!text.trim()) {
        message = 'Enter a value.';
      } else if (!Number.isFinite(value) || value < field.min || value > field.max) {
        message = `Enter a number from ${range(field)}.`;
      } else if ((value - field.min) % field.step !== 0) {
        message = field.step === 1 ? 'Enter a whole number.' : 'Enter a value in half-hour increments.';
      }
      if (message) {
        nextErrors[field.key] = message;
        firstInvalid ??= field.key;
      } else {
        changes[field.key] = value;
      }
    }
    if (keepRetryingPendingDraft !== undefined && keepRetryingPendingDraft !== settings.keep_retrying_pending_requests) {
      changes.keep_retrying_pending_requests = keepRetryingPendingDraft;
    }

    setErrors(nextErrors);
    if (firstInvalid) {
      const input = form.elements.namedItem(firstInvalid);
      setSaveStatus('invalid');
      if (input instanceof HTMLElement) requestAnimationFrame(() => input.focus());
      return;
    }
    if (Object.keys(changes).length === 0) return;

    pendingSave.current = true;
    setSaveStatus('saving');
    try {
      await api.put('/settings', changes);
      if (!active.current) return;
      setDraft({});
      setKeepRetryingPendingDraft(undefined);
      setSaveStatus('saved');
      void readAudit();
      await readSettings();
    } catch {
      if (active.current) setSaveStatus('error');
    } finally {
      pendingSave.current = false;
    }
  };

  const saving = saveStatus === 'saving';
  const settingsBusy = settingsStatus === 'loading';
  const readbackFailed = settingsStatus === 'error' && settings !== null;
  const hasDraftChanges = Object.keys(draft).length > 0
    || (keepRetryingPendingDraft !== undefined && settings !== null && keepRetryingPendingDraft !== settings.keep_retrying_pending_requests);

  return (
    <div className="min-w-0">
      <ConsolePageHeader title="Settings" />
      <div className="space-y-6">
        <Card aria-labelledby="runtime-settings-heading" className="min-w-0 gap-4 p-4 sm:p-6">
          <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
            <h2 id="runtime-settings-heading" className="text-xl font-semibold">Runtime settings</h2>
            <p className="text-sm text-foreground/80">
              Config version <strong className="font-mono">{settings ? `#${settings.config_version}` : 'Unavailable'}</strong>
              {settings && settingsBusy ? ' · Checking…' : null}
              {readbackFailed ? ' · Stale' : null}
            </p>
          </div>
          {settingsBusy ? (
            <ConsoleFeedback state="loading" title={settings ? 'Reading persisted settings…' : 'Loading runtime settings…'} />
          ) : null}
          {settingsStatus === 'error' ? (
            <ConsoleFeedback
              state={readbackFailed ? 'stale' : 'error'}
              title="Couldn't load runtime settings."
              description={readbackFailed ? 'Showing the last loaded runtime settings.' : 'Check the gateway connection and retry.'}
              retryLabel={readbackFailed ? 'Retry settings readback' : 'Retry settings'}
              onRetry={() => void readSettings()}
            />
          ) : null}
          {settings ? (
            <>
              <Form validationBehavior="aria" aria-busy={saving || settingsBusy} className="min-w-0 space-y-5" onSubmit={save}>
                {groups.map((group) => (
                  <fieldset key={group.label} className="min-w-0" disabled={saving || settingsBusy}>
                    <legend className="mb-2 font-semibold">{group.label}</legend>
                    <div className="grid min-w-0 grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
                      {group.fields.map((field) => (
                        <TextField
                          key={field.key}
                          name={field.key}
                          type="number"
                          value={draft[field.key] ?? String(settings[field.key])}
                          onChange={(value) => editField(field.key, value)}
                          isInvalid={Boolean(errors[field.key])}
                          isDisabled={saving || settingsBusy}
                        >
                          <Label>{field.label}</Label>
                          <Input className="min-h-11 w-full text-base tabular-nums" min={field.min} max={field.max} step={field.step} />
                          <Description className="text-foreground/80">{range(field)}{field.step === 0.5 ? ' in half-hour increments' : ''}{field.hint ? ` · ${field.hint}` : ''}</Description>
                          {errors[field.key] ? <FieldError className="text-danger-soft-foreground">{errors[field.key]}</FieldError> : null}
                        </TextField>
                      ))}
                    </div>
                    {group.label === 'Retries' ? (
                      <div className="mt-4">
                        <Checkbox
                          className="min-h-11 items-start"
                          name="keep_retrying_pending_requests"
                          isSelected={keepRetryingPendingDraft ?? settings.keep_retrying_pending_requests}
                          onChange={editKeepRetryingPending}
                          isDisabled={saving || settingsBusy}
                        >
                          <Checkbox.Control className="mt-0.5"><Checkbox.Indicator /></Checkbox.Control>
                          <Checkbox.Content>
                            <Label>Keep retrying pending requests</Label>
                            <Description className="text-foreground/80">
                              Keep retrying HTTP 429 &ldquo;Too many pending requests&rdquo; responses on the same key until the overall request deadline instead of stopping after two retries.
                            </Description>
                          </Checkbox.Content>
                        </Checkbox>
                      </div>
                    ) : null}
                  </fieldset>
                ))}
                <Button type="submit" className="min-h-11 [--button-fg:var(--eclipse)]" isDisabled={settingsBusy || saving || !hasDraftChanges} isPending={saving}>
                  {saving ? 'Saving settings…' : 'Save settings'}
                </Button>
              </Form>
              {saveStatus === 'invalid' || saveStatus === 'error' ? (
                <Alert role="alert" status="danger">
                  <Alert.Indicator />
                  <Alert.Content>
                    <Alert.Title>Couldn't save settings.</Alert.Title>
                    <Alert.Description className="text-foreground">
                      {saveStatus === 'invalid' ? 'Review the highlighted values.' : 'Check the gateway connection and try saving again. Your edits are still in the form.'}
                    </Alert.Description>
                  </Alert.Content>
                </Alert>
              ) : null}
              {saveStatus === 'saved' ? (
                <Alert role="status" status="success">
                  <Alert.Indicator />
                  <Alert.Content><Alert.Title>Settings saved</Alert.Title></Alert.Content>
                </Alert>
              ) : null}
            </>
          ) : null}
        </Card>

        <Card aria-labelledby="audit-history-heading" className="min-w-0 gap-4 p-4 sm:p-6">
          <h2 id="audit-history-heading" className="text-xl font-semibold">Security and admin audit log</h2>
          {auditStatus === 'error' ? (
            <ConsoleFeedback
              state={audits ? 'stale' : 'error'}
              title="Couldn't load audit history."
              description={audits ? 'Showing the last loaded audit history.' : 'Check the gateway connection and retry.'}
              retryLabel="Retry audit history"
              onRetry={() => void readAudit()}
            />
          ) : null}
          {auditStatus === 'loading' && audits ? <ConsoleFeedback state="loading" title="Refreshing audit history…" /> : null}
          {audits || auditStatus === 'loading' ? (
            <ConsoleDataRegion
              label="Security and admin audit history"
              state={audits ? 'ready' : 'loading'}
              columns={auditColumns}
              rows={audits ?? []}
              rowKey={(entry) => entry.id}
              emptyState={{
                kind: 'empty',
                title: 'No audit entries yet',
                description: 'Security and admin actions will appear here when recorded.',
              }}
            />
          ) : null}
        </Card>
      </div>
    </div>
  );
}
