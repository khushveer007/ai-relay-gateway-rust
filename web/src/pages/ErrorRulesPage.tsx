import { useEffect, useState } from 'react';
import { FlaskConical, Plus, ShieldAlert, Trash2 } from 'lucide-react';
import { api, type ErrorAction, type ErrorRuleDTO, type ProviderDTO } from '@/lib/api';
import {
  Badge,
  Button,
  Card,
  Field,
  Input,
  Modal,
  PageHeader,
  Select,
  Textarea,
  useToast,
} from '@/components/ui';

const ACTIONS: ErrorAction[] = [
  'EXHAUSTED',
  'INVALID_KEY',
  'RATE_LIMITED',
  'UPSTREAM_ERROR',
  'CLIENT_ERROR',
];

export function ErrorRulesPage() {
  const { toast } = useToast();
  const [rules, setRules] = useState<ErrorRuleDTO[]>([]);
  const [providers, setProviders] = useState<ProviderDTO[]>([]);
  const [modalOpen, setModalOpen] = useState(false);
  const [editing, setEditing] = useState<ErrorRuleDTO | null>(null);

  const [providerId, setProviderId] = useState('');
  const [priority, setPriority] = useState('100');
  const [statusCodes, setStatusCodes] = useState('');
  const [bodyRegex, setBodyRegex] = useState('');
  const [action, setAction] = useState<ErrorAction>('RATE_LIMITED');
  const [cooldownS, setCooldownS] = useState('60');
  const [note, setNote] = useState('');
  const [enabled, setEnabled] = useState(true);

  // Rule tester state
  const [testProviderId, setTestProviderId] = useState('0');
  const [testStatus, setTestStatus] = useState('200');
  const [testRetryAfter, setTestRetryAfter] = useState('');
  const [testBody, setTestBody] = useState('{"error":{"message":"insufficient_quota"}}');
  const [testResult, setTestResult] = useState<{
    action: ErrorAction;
    rule_id: number | null;
    cooldown_s: number | null;
    reason: string;
  } | null>(null);

  const load = async () => {
    try {
      const [rRes, pRes] = await Promise.all([
        api.get<{ rules: ErrorRuleDTO[] }>('/rules'),
        api.get<{ providers: ProviderDTO[] }>('/providers'),
      ]);
      setRules(rRes.rules);
      setProviders(pRes.providers);
    } catch (e) {
      toast((e as Error).message, 'error');
    }
  };

  useEffect(() => {
    void load();
  }, []);

  const providerMap = new Map(providers.map((p) => [p.id, p.name]));

  const openCreate = () => {
    setEditing(null);
    setProviderId('');
    setPriority('100');
    setStatusCodes('');
    setBodyRegex('');
    setAction('RATE_LIMITED');
    setCooldownS('60');
    setNote('');
    setEnabled(true);
    setModalOpen(true);
  };

  const openEdit = (r: ErrorRuleDTO) => {
    setEditing(r);
    setProviderId(r.provider_id ? String(r.provider_id) : '');
    setPriority(String(r.priority));
    setStatusCodes(r.status_codes);
    setBodyRegex(r.body_regex ?? '');
    setAction(r.action);
    setCooldownS(String(r.cooldown_s ?? 60));
    setNote(r.note ?? '');
    setEnabled(r.enabled);
    setModalOpen(true);
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const payload = {
      provider_id: providerId ? Number(providerId) : null,
      priority: Number(priority) || 100,
      status_codes: statusCodes,
      body_regex: bodyRegex.trim() || null,
      action,
      cooldown_s: action === 'RATE_LIMITED' ? Number(cooldownS) || 60 : null,
      note: note.trim() || null,
      enabled,
    };
    try {
      if (editing) {
        await api.put(`/rules/${editing.id}`, payload);
        toast('Updated error rule', 'success');
      } else {
        await api.post('/rules', payload);
        toast('Created error rule', 'success');
      }
      setModalOpen(false);
      await load();
    } catch (err) {
      toast((err as Error).message, 'error');
    }
  };

  const removeRule = async (r: ErrorRuleDTO) => {
    if (!confirm('Delete this error classification rule?')) return;
    try {
      await api.del(`/rules/${r.id}`);
      toast('Deleted rule', 'success');
      await load();
    } catch (e) {
      toast((e as Error).message, 'error');
    }
  };

  const runTest = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const res = await api.post<{
        action: ErrorAction;
        rule_id: number | null;
        cooldown_s: number | null;
        reason: string;
      }>('/rules/test', {
        provider_id: Number(testProviderId) || 0,
        status: Number(testStatus) || 200,
        body: testBody,
        retry_after: testRetryAfter.trim() || null,
      });
      setTestResult(res);
    } catch (err) {
      toast((err as Error).message, 'error');
    }
  };

  return (
    <div>
      <PageHeader
        title="Error Classification Rules"
        description="ReDoS-safe linear-time regex & HTTP status rules evaluated per-provider first, then globally by priority."
        actions={
          <Button onClick={openCreate}>
            <Plus className="h-4 w-4" />
            Add Rule
          </Button>
        }
      />

      {/* Interactive Rule Tester */}
      <Card className="mb-6 p-5">
        <div className="mb-3 flex items-center gap-2">
          <FlaskConical className="h-4 w-4 text-[var(--accent)]" />
          <h2 className="text-sm font-semibold">Interactive Error Rule Tester</h2>
        </div>
        <form onSubmit={runTest} className="space-y-3">
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-4">
            <Field label="Provider Context">
              <Select value={testProviderId} onChange={(e) => setTestProviderId(e.target.value)}>
                <option value="0">Global rules only</option>
                {providers.map((p) => (
                  <option key={p.id} value={String(p.id)}>
                    {p.name}
                  </option>
                ))}
              </Select>
            </Field>
            <Field label="HTTP Status (200 = embedded)">
              <Input type="number" value={testStatus} onChange={(e) => setTestStatus(e.target.value)} />
            </Field>
            <Field label="Retry-After Header">
              <Input value={testRetryAfter} onChange={(e) => setTestRetryAfter(e.target.value)} placeholder="optional (e.g. 90)" />
            </Field>
            <div className="flex items-end">
              <Button type="submit" className="w-full">
                Classify Sample
              </Button>
            </div>
          </div>
          <Field label="Sample Response Body (JSON or SSE event)">
            <Textarea
              rows={2}
              value={testBody}
              onChange={(e) => setTestBody(e.target.value)}
              className="font-mono text-xs"
            />
          </Field>
        </form>
        {testResult && (
          <div className="mt-3 flex flex-wrap items-center gap-3 rounded-lg border border-[var(--border)] bg-[var(--bg)] px-4 py-3 text-sm">
            <Badge
              tone={
                testResult.action === 'CLIENT_ERROR'
                  ? 'neutral'
                  : testResult.action === 'RATE_LIMITED'
                    ? 'warning'
                    : 'danger'
              }
            >
              {testResult.action}
            </Badge>
            <span className="text-xs text-[var(--muted)]">
              Rule: <strong className="text-[var(--fg)]">{testResult.rule_id ? `#${testResult.rule_id}` : 'default fallback'}</strong>
            </span>
            {testResult.cooldown_s !== null && (
              <span className="text-xs text-[var(--muted)]">
                Cooldown: <strong className="text-[var(--fg)]">{testResult.cooldown_s}s</strong>
              </span>
            )}
            <span className="text-xs text-[var(--muted)] truncate">Reason: {testResult.reason}</span>
          </div>
        )}
      </Card>

      {/* Rules Table */}
      <Card className="overflow-hidden">
        <div className="overflow-x-auto">
          <table className="w-full text-left text-sm">
            <thead className="border-b border-[var(--border)] bg-[var(--surface-2)] text-xs text-[var(--muted)]">
              <tr>
                <th className="px-4 py-3">Scope / Prio</th>
                <th className="px-4 py-3">Status</th>
                <th className="px-4 py-3">Body Regex / Note</th>
                <th className="px-4 py-3">Action</th>
                <th className="px-4 py-3 text-right">Actions</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-[var(--border)]">
              {rules.map((r) => (
                <tr key={r.id} className={!r.enabled ? 'opacity-50' : 'hover:bg-[var(--surface-2)]/50'}>
                  <td className="px-4 py-3">
                    <div className="flex items-center gap-1.5">
                      <Badge tone={r.provider_id ? 'info' : 'neutral'}>
                        {r.provider_id ? providerMap.get(r.provider_id) ?? `#${r.provider_id}` : 'Global'}
                      </Badge>
                      <span className="font-mono text-xs text-[var(--muted)]">P{r.priority}</span>
                    </div>
                  </td>
                  <td className="px-4 py-3 font-mono text-xs">{r.status_codes || 'any'}</td>
                  <td className="px-4 py-3 max-w-md">
                    {r.body_regex && (
                      <code className="block truncate rounded bg-[var(--surface-2)] px-1.5 py-0.5 font-mono text-[11px]">
                        {r.body_regex}
                      </code>
                    )}
                    {r.note && <div className="mt-1 text-xs text-[var(--muted)]">{r.note}</div>}
                  </td>
                  <td className="px-4 py-3">
                    <Badge
                      tone={
                        r.action === 'CLIENT_ERROR'
                          ? 'neutral'
                          : r.action === 'RATE_LIMITED'
                            ? 'warning'
                            : 'danger'
                      }
                    >
                      {r.action}
                      {r.cooldown_s ? ` (${r.cooldown_s}s)` : ''}
                    </Badge>
                  </td>
                  <td className="px-4 py-3 text-right">
                    {r.origin === 'drop_list' ? (
                      <span className="text-xs text-[var(--muted)]">Managed in Provider</span>
                    ) : (
                      <div className="flex justify-end gap-1.5">
                        <Button variant="outline" size="sm" onClick={() => openEdit(r)}>
                          Edit
                        </Button>
                        <Button variant="ghost" size="icon" onClick={() => void removeRule(r)}>
                          <Trash2 className="h-4 w-4 text-red-500" />
                        </Button>
                      </div>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </Card>

      <Modal open={modalOpen} onClose={() => setModalOpen(false)} title={editing ? 'Edit Error Rule' : 'Add Error Rule'}>
        <form onSubmit={handleSubmit} className="space-y-4">
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
            <Field label="Scope">
              <Select value={providerId} onChange={(e) => setProviderId(e.target.value)}>
                <option value="">Global (all providers)</option>
                {providers.map((p) => (
                  <option key={p.id} value={String(p.id)}>
                    {p.name}
                  </option>
                ))}
              </Select>
            </Field>
            <Field label="Priority (lower first)">
              <Input type="number" min={0} value={priority} onChange={(e) => setPriority(e.target.value)} />
            </Field>
            <Field label="Action">
              <Select value={action} onChange={(e) => setAction(e.target.value as ErrorAction)}>
                {ACTIONS.map((a) => (
                  <option key={a} value={a}>
                    {a}
                  </option>
                ))}
              </Select>
            </Field>
          </div>
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <Field label="HTTP Status Codes" hint='Examples: "402", "401,403", "500-599", or blank for any (incl. 200)'>
              <Input value={statusCodes} onChange={(e) => setStatusCodes(e.target.value)} placeholder="429" />
            </Field>
            {action === 'RATE_LIMITED' && (
              <Field label="Cooldown (seconds)">
                <Input type="number" min={1} value={cooldownS} onChange={(e) => setCooldownS(e.target.value)} />
              </Field>
            )}
          </div>
          <Field label="Body Regex (case-insensitive, ReDoS-safe)">
            <Textarea
              rows={2}
              value={bodyRegex}
              onChange={(e) => setBodyRegex(e.target.value)}
              placeholder="insufficient[_ ]?quota|余额不足"
              className="font-mono text-xs"
            />
          </Field>
          <Field label="Note">
            <Input value={note} onChange={(e) => setNote(e.target.value)} placeholder="Describe what this rule matches" />
          </Field>
          <label className="flex items-center gap-2 text-sm">
            <input type="checkbox" checked={enabled} onChange={(e) => setEnabled(e.target.checked)} />
            Enabled
          </label>
          <div className="flex justify-end gap-2 border-t border-[var(--border)] pt-4">
            <Button type="button" variant="outline" onClick={() => setModalOpen(false)}>
              Cancel
            </Button>
            <Button type="submit">
              <ShieldAlert className="h-4 w-4" />
              {editing ? 'Save Rule' : 'Create Rule'}
            </Button>
          </div>
        </form>
      </Modal>
    </div>
  );
}
