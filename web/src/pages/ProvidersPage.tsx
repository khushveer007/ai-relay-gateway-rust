import { useEffect, useState } from 'react';
import {
  CheckCircle2,
  Download,
  Edit3,
  Plus,
  RefreshCw,
  Server,
  Trash2,
  Wallet,
  Wifi,
} from 'lucide-react';
import {
  api,
  type BalanceMode,
  type KeyStrategy,
  type ProtocolMode,
  type ProviderDTO,
  type RecheckMode,
  type WireFormat,
} from '@/lib/api';
import { fmtMs } from '@/lib/format';
import {
  Badge,
  Button,
  Card,
  Field,
  Input,
  Modal,
  PageHeader,
  Select,
  StatusBadge,
  Textarea,
  useToast,
} from '@/components/ui';

const TEXT_FORMATS: WireFormat[] = ['anthropic', 'openai-chat', 'openai-responses'];
const ALL_FORMATS: WireFormat[] = [...TEXT_FORMATS, 'openai-image-generation', 'openai-image-edit'];

interface ProviderFormState {
  name: string;
  provider_type: string;
  base_url: string;
  formats: WireFormat[];
  protocol_mode: ProtocolMode;
  key_strategy: KeyStrategy;
  model_map_text: string;
  model_allowlist: boolean;
  balance_mode: BalanceMode;
  balance_path: string;
  balance_field: string;
  balance_divisor: string;
  recheck_mode: RecheckMode;
  recheck_hours: string;
  test_model: string;
  parse_usage: boolean;
  timeout_ms: string;
  stream_idle_timeout_ms: string;
  max_concurrency: string;
  cb_failure_threshold: string;
  cb_cooldown_s: string;
  extra_headers_text: string;
  drop_codes: string;
  drop_message: string;
  enabled: boolean;
  keys: string;
  alias_prefix: string;
}

function emptyForm(): ProviderFormState {
  return {
    name: '',
    provider_type: 'relay',
    base_url: '',
    formats: [...TEXT_FORMATS],
    protocol_mode: 'passthrough',
    key_strategy: 'sequential',
    model_map_text: '',
    model_allowlist: false,
    balance_mode: 'standard',
    balance_path: '',
    balance_field: '',
    balance_divisor: '1',
    recheck_mode: 'auto',
    recheck_hours: '6',
    test_model: '',
    parse_usage: true,
    timeout_ms: '60000',
    stream_idle_timeout_ms: '90000',
    max_concurrency: '0',
    cb_failure_threshold: '5',
    cb_cooldown_s: '60',
    extra_headers_text: '',
    drop_codes: '',
    drop_message: '',
    enabled: true,
    keys: '',
    alias_prefix: '',
  };
}

function formFromProvider(p: ProviderDTO): ProviderFormState {
  const modelMapLines = Object.entries(p.model_map)
    .map(([k, v]) => `${k}=${v}`)
    .join('\n');
  const headerLines = Object.entries(p.extra_headers)
    .map(([k, v]) => `${k}: ${v}`)
    .join('\n');
  return {
    name: p.name,
    provider_type: p.provider_type,
    base_url: p.base_url,
    formats: p.formats,
    protocol_mode: p.protocol_mode,
    key_strategy: p.key_strategy,
    model_map_text: modelMapLines,
    model_allowlist: p.model_allowlist,
    balance_mode: p.balance_mode,
    balance_path: p.balance_path ?? '',
    balance_field: p.balance_field ?? '',
    balance_divisor: String(p.balance_divisor ?? 1),
    recheck_mode: p.recheck_mode,
    recheck_hours: String(p.recheck_hours ?? 6),
    test_model: p.test_model ?? '',
    parse_usage: p.parse_usage,
    timeout_ms: String(p.timeout_ms),
    stream_idle_timeout_ms: String(p.stream_idle_timeout_ms),
    max_concurrency: String(p.max_concurrency),
    cb_failure_threshold: String(p.cb_failure_threshold),
    cb_cooldown_s: String(p.cb_cooldown_s),
    extra_headers_text: headerLines,
    drop_codes: p.drop_codes ?? '',
    drop_message: p.drop_message ?? '',
    enabled: p.enabled,
    keys: '',
    alias_prefix: '',
  };
}

function parseKeyValueLines(text: string, sep: '=' | ':'): Record<string, string> {
  const out: Record<string, string> = {};
  for (const rawLine of text.split('\n')) {
    const line = rawLine.trim();
    if (!line || line.startsWith('#')) continue;
    const idx = line.indexOf(sep);
    if (idx > 0) {
      const k = line.slice(0, idx).trim();
      const v = line.slice(idx + 1).trim();
      if (k && v) out[k] = v;
    }
  }
  return out;
}

export function ProvidersPage() {
  const { toast } = useToast();
  const [providers, setProviders] = useState<ProviderDTO[]>([]);
  const [loading, setLoading] = useState(true);
  const [modalOpen, setModalOpen] = useState(false);
  const [editing, setEditing] = useState<ProviderDTO | null>(null);
  const [form, setForm] = useState<ProviderFormState>(emptyForm());
  const [saving, setSaving] = useState(false);
  const [testingConn, setTestingConn] = useState(false);
  const [connResult, setConnResult] = useState<string | null>(null);

  const load = async () => {
    setLoading(true);
    try {
      const res = await api.get<{ providers: ProviderDTO[] }>('/providers');
      setProviders(res.providers);
    } catch (e) {
      toast((e as Error).message, 'error');
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void load();
  }, []);

  const openCreate = () => {
    setEditing(null);
    setForm(emptyForm());
    setConnResult(null);
    setModalOpen(true);
  };

  const openEdit = (p: ProviderDTO) => {
    setEditing(p);
    setForm(formFromProvider(p));
    setConnResult(null);
    setModalOpen(true);
  };

  const toggleFormat = (fmt: WireFormat) => {
    setForm((prev) => {
      const has = prev.formats.includes(fmt);
      const next = has ? prev.formats.filter((f) => f !== fmt) : [...prev.formats, fmt];
      return { ...prev, formats: next.length ? next : prev.formats };
    });
  };

  const handleTestConnection = async () => {
    setTestingConn(true);
    setConnResult(null);
    try {
      const res = await api.post<{ ok: boolean; count?: number; ms: number; status?: number; message?: string }>(
        '/providers/test-connection',
        {
          base_url: form.base_url,
          extra_headers: parseKeyValueLines(form.extra_headers_text, ':'),
          keys: form.keys || undefined,
          provider_id: editing?.id,
        },
      );
      if (res.ok) {
        setConnResult(`Connected! Found ${res.count ?? 0} models in ${res.ms}ms`);
      } else {
        setConnResult(`Failed (${res.status ? `HTTP ${res.status}` : 'network'}): ${res.message}`);
      }
    } catch (e) {
      setConnResult(`Error: ${(e as Error).message}`);
    } finally {
      setTestingConn(false);
    }
  };

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    try {
      const payload = {
        name: form.name,
        provider_type: form.provider_type,
        base_url: form.base_url,
        formats: form.formats,
        protocol_mode: form.protocol_mode,
        key_strategy: form.key_strategy,
        model_map: parseKeyValueLines(form.model_map_text, '='),
        model_allowlist: form.model_allowlist,
        balance_mode: form.balance_mode,
        balance_path: form.balance_path || null,
        balance_field: form.balance_field || null,
        balance_divisor: Number(form.balance_divisor) || 1,
        recheck_mode: form.recheck_mode,
        recheck_hours: Number(form.recheck_hours) || 6,
        test_model: form.test_model || null,
        parse_usage: form.parse_usage,
        timeout_ms: Number(form.timeout_ms) || 60000,
        stream_idle_timeout_ms: Number(form.stream_idle_timeout_ms) || 90000,
        max_concurrency: Number(form.max_concurrency) || 0,
        cb_failure_threshold: Number(form.cb_failure_threshold) || 5,
        cb_cooldown_s: Number(form.cb_cooldown_s) || 60,
        extra_headers: parseKeyValueLines(form.extra_headers_text, ':'),
        drop_codes: form.drop_codes,
        drop_message: form.drop_message,
        enabled: form.enabled,
        ...(editing ? {} : { keys: form.keys, alias_prefix: form.alias_prefix || undefined }),
      };

      if (editing) {
        await api.put(`/providers/${editing.id}`, payload);
        toast(`Updated provider "${form.name}"`, 'success');
      } else {
        await api.post('/providers', payload);
        toast(`Created provider "${form.name}"`, 'success');
      }
      setModalOpen(false);
      await load();
    } catch (err) {
      toast((err as Error).message, 'error');
    } finally {
      setSaving(false);
    }
  };

  const toggleEnabled = async (p: ProviderDTO) => {
    try {
      await api.put(`/providers/${p.id}`, { enabled: !p.enabled });
      toast(`${p.name} ${p.enabled ? 'disabled' : 'enabled'}`, 'success');
      await load();
    } catch (e) {
      toast((e as Error).message, 'error');
    }
  };

  const fetchModels = async (p: ProviderDTO) => {
    try {
      const res = await api.post<{ models: string[] }>(`/providers/${p.id}/fetch-models`);
      toast(`Fetched ${res.models.length} models for ${p.name}`, 'success');
      await load();
    } catch (e) {
      toast((e as Error).message, 'error');
    }
  };

  const checkBalances = async (p: ProviderDTO) => {
    try {
      const res = await api.post<{ results: Array<{ balance: number | null }> }>(
        `/providers/${p.id}/check-balances`,
      );
      toast(`Checked ${res.results.length} key balances on ${p.name}`, 'success');
      await load();
    } catch (e) {
      toast((e as Error).message, 'error');
    }
  };

  const removeProvider = async (p: ProviderDTO) => {
    if (!confirm(`Delete provider "${p.name}" and all its API keys?`)) return;
    try {
      await api.del(`/providers/${p.id}`);
      toast(`Deleted provider "${p.name}"`, 'success');
      await load();
    } catch (e) {
      toast((e as Error).message, 'error');
    }
  };

  return (
    <div>
      <PageHeader
        title="Providers"
        description="Configure upstream AI providers, relays, model mappings, timeouts, circuit breakers, and key strategies."
        actions={
          <>
            <Button variant="outline" onClick={() => void load()} disabled={loading}>
              <RefreshCw className={`h-4 w-4 ${loading ? 'animate-spin' : ''}`} />
              Refresh
            </Button>
            <Button onClick={openCreate}>
              <Plus className="h-4 w-4" />
              Add Provider
            </Button>
          </>
        }
      />

      {providers.length === 0 ? (
        <Card className="p-10 text-center">
          <Server className="mx-auto h-10 w-10 text-[var(--muted)]" />
          <h3 className="mt-3 text-base font-semibold">No providers yet</h3>
          <p className="mt-1 text-sm text-[var(--muted)]">
            Add an OpenAI, Anthropic, Responses API, or third-party relay provider to start routing traffic.
          </p>
          <Button className="mt-4" onClick={openCreate}>
            <Plus className="h-4 w-4" />
            Add First Provider
          </Button>
        </Card>
      ) : (
        <div className="space-y-4">
          {providers.map((p) => {
            const activeKeys = p.keys.filter((k) => k.status === 'active').length;
            return (
              <Card key={p.id} className="p-5">
                <div className="flex flex-wrap items-start justify-between gap-4">
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <h3 className="text-base font-semibold">{p.name}</h3>
                      <StatusBadge status={p.enabled ? 'active' : 'disabled'} />
                      {p.circuit && p.circuit.state !== 'closed' && (
                        <StatusBadge status={`circuit:${p.circuit.state}`} />
                      )}
                      <Badge tone="info">{p.key_strategy}</Badge>
                      {p.protocol_mode === 'translate' && <Badge tone="warning">translate</Badge>}
                      {p.model_allowlist && <Badge tone="neutral">allowlist</Badge>}
                    </div>
                    <div className="mt-1 font-mono text-xs text-[var(--muted)] truncate">{p.base_url}</div>
                    <div className="mt-3 flex flex-wrap gap-2 text-xs text-[var(--muted)]">
                      <span>Formats: {p.formats.join(', ')}</span>
                      <span>·</span>
                      <span>
                        Keys: <strong className="text-[var(--fg)]">{activeKeys}</strong>/{p.keys.length} active
                      </span>
                      <span>·</span>
                      <span>Models: {p.models.length}</span>
                      <span>·</span>
                      <span>Timeout: {fmtMs(p.timeout_ms)}</span>
                      {p.routes.length > 0 && (
                        <>
                          <span>·</span>
                          <span>Routes: {p.routes.join(', ')}</span>
                        </>
                      )}
                    </div>
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    <Button variant="outline" size="sm" onClick={() => void fetchModels(p)}>
                      <Download className="h-3.5 w-3.5" />
                      Models
                    </Button>
                    {p.balance_mode !== 'none' && (
                      <Button variant="outline" size="sm" onClick={() => void checkBalances(p)}>
                        <Wallet className="h-3.5 w-3.5" />
                        Balances
                      </Button>
                    )}
                    <Button variant="outline" size="sm" onClick={() => void toggleEnabled(p)}>
                      {p.enabled ? 'Disable' : 'Enable'}
                    </Button>
                    <Button variant="outline" size="sm" onClick={() => openEdit(p)}>
                      <Edit3 className="h-3.5 w-3.5" />
                      Edit
                    </Button>
                    <Button variant="ghost" size="icon" onClick={() => void removeProvider(p)} aria-label="Delete">
                      <Trash2 className="h-4 w-4 text-red-500" />
                    </Button>
                  </div>
                </div>
              </Card>
            );
          })}
        </div>
      )}

      <Modal
        open={modalOpen}
        onClose={() => setModalOpen(false)}
        title={editing ? `Edit Provider — ${editing.name}` : 'Add Provider'}
        maxWidth="max-w-3xl"
      >
        <form onSubmit={handleSave} className="space-y-4">
          <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
            <Field label="Provider Name">
              <Input
                required
                value={form.name}
                onChange={(e) => setForm({ ...form, name: e.target.value })}
                placeholder="e.g. anthropic-main or relay-sg"
              />
            </Field>
            <Field label="Provider Type">
              <Select
                value={form.provider_type}
                onChange={(e) => setForm({ ...form, provider_type: e.target.value })}
              >
                <option value="relay">Third-Party Relay</option>
                <option value="openai">OpenAI Compatible</option>
                <option value="anthropic">Anthropic Compatible</option>
                <option value="openai-responses">OpenAI Responses</option>
                <option value="custom">Custom</option>
              </Select>
            </Field>
          </div>

          <Field label="Upstream Base URL" hint="Accepts base URL with or without trailing /v1. Protected by SSRF validation.">
            <div className="flex gap-2">
              <Input
                required
                value={form.base_url}
                onChange={(e) => setForm({ ...form, base_url: e.target.value })}
                placeholder="https://api.openai.com/v1"
              />
              <Button type="button" variant="outline" onClick={handleTestConnection} disabled={testingConn || !form.base_url}>
                <Wifi className="h-4 w-4" />
                {testingConn ? 'Testing…' : 'Test'}
              </Button>
            </div>
            {connResult && (
              <div className="mt-1 flex items-center gap-1.5 text-xs text-[var(--muted)]">
                <CheckCircle2 className="h-3.5 w-3.5" />
                {connResult}
              </div>
            )}
          </Field>

          {!editing && (
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
              <div className="sm:col-span-2">
                <Field label="Initial API Keys" hint="One per line or comma-separated. Encrypted with AES-256-GCM at rest.">
                  <Textarea
                    rows={3}
                    value={form.keys}
                    onChange={(e) => setForm({ ...form, keys: e.target.value })}
                    placeholder="sk-..."
                    className="font-mono text-xs"
                  />
                </Field>
              </div>
              <Field label="Alias Prefix (optional)">
                <Input
                  value={form.alias_prefix}
                  onChange={(e) => setForm({ ...form, alias_prefix: e.target.value })}
                  placeholder="acct"
                />
              </Field>
            </div>
          )}

          <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
            <Field label="Wire Formats">
              <div className="flex flex-wrap gap-2 pt-1">
                {ALL_FORMATS.map((fmt) => (
                  <button
                    key={fmt}
                    type="button"
                    onClick={() => toggleFormat(fmt)}
                    className={`rounded-md border px-2 py-1 text-xs cursor-pointer ${
                      form.formats.includes(fmt)
                        ? 'border-[var(--accent)] bg-[var(--accent)]/15 text-[var(--accent)] font-medium'
                        : 'border-[var(--border)] text-[var(--muted)]'
                    }`}
                  >
                    {fmt}
                  </button>
                ))}
              </div>
            </Field>
            <Field label="Key Selection Strategy">
              <Select
                value={form.key_strategy}
                onChange={(e) => setForm({ ...form, key_strategy: e.target.value as KeyStrategy })}
              >
                <option value="sequential">Sequential (drain #1 first)</option>
                <option value="round_robin">Round-Robin</option>
                <option value="weighted">Weighted</option>
              </Select>
            </Field>
            <Field label="Protocol Mode">
              <Select
                value={form.protocol_mode}
                onChange={(e) => setForm({ ...form, protocol_mode: e.target.value as ProtocolMode })}
              >
                <option value="passthrough">Passthrough (recommended)</option>
                <option value="translate">Translate (OpenAI ↔ Anthropic)</option>
              </Select>
            </Field>
          </div>

          <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
            <Field label="Model Mapping (client=upstream per line)" hint="Supports exact names and globs (* and ?).">
              <Textarea
                rows={3}
                value={form.model_map_text}
                onChange={(e) => setForm({ ...form, model_map_text: e.target.value })}
                placeholder="claude-3-7-sonnet-*=claude-3-7-sonnet-20250219"
                className="font-mono text-xs"
              />
            </Field>
            <Field label="Custom HTTP Headers (Name: Value per line)">
              <Textarea
                rows={3}
                value={form.extra_headers_text}
                onChange={(e) => setForm({ ...form, extra_headers_text: e.target.value })}
                placeholder="X-Custom-Header: value"
                className="font-mono text-xs"
              />
            </Field>
          </div>

          <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
            <Field label="Timeout (ms)">
              <Input type="number" value={form.timeout_ms} onChange={(e) => setForm({ ...form, timeout_ms: e.target.value })} />
            </Field>
            <Field label="Stream Idle (ms)">
              <Input
                type="number"
                value={form.stream_idle_timeout_ms}
                onChange={(e) => setForm({ ...form, stream_idle_timeout_ms: e.target.value })}
              />
            </Field>
            <Field label="Max Concurrency">
              <Input
                type="number"
                value={form.max_concurrency}
                onChange={(e) => setForm({ ...form, max_concurrency: e.target.value })}
              />
            </Field>
            <Field label="CB Threshold">
              <Input
                type="number"
                value={form.cb_failure_threshold}
                onChange={(e) => setForm({ ...form, cb_failure_threshold: e.target.value })}
              />
            </Field>
          </div>

          <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
            <Field label="Balance Mode">
              <Select
                value={form.balance_mode}
                onChange={(e) => setForm({ ...form, balance_mode: e.target.value as BalanceMode })}
              >
                <option value="standard">Standard OpenAI/new-api</option>
                <option value="custom">Custom JSON Endpoint</option>
                <option value="none">None</option>
              </Select>
            </Field>
            <Field label="Recheck Mode">
              <Select
                value={form.recheck_mode}
                onChange={(e) => setForm({ ...form, recheck_mode: e.target.value as RecheckMode })}
              >
                <option value="auto">Auto (balance → 1-token test)</option>
                <option value="balance">Balance Only</option>
                <option value="manual">Manual Only</option>
              </Select>
            </Field>
            <Field label="Test Model">
              <Input
                value={form.test_model}
                onChange={(e) => setForm({ ...form, test_model: e.target.value })}
                placeholder="gpt-4o-mini"
              />
            </Field>
          </div>

          {form.balance_mode === 'custom' && (
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
              <Field label="Balance Path">
                <Input
                  value={form.balance_path}
                  onChange={(e) => setForm({ ...form, balance_path: e.target.value })}
                  placeholder="/api/usage/token"
                />
              </Field>
              <Field label="JSON Field Path">
                <Input
                  value={form.balance_field}
                  onChange={(e) => setForm({ ...form, balance_field: e.target.value })}
                  placeholder="data.total_available"
                />
              </Field>
              <Field label="Divisor">
                <Input
                  value={form.balance_divisor}
                  onChange={(e) => setForm({ ...form, balance_divisor: e.target.value })}
                  placeholder="500000"
                />
              </Field>
            </div>
          )}

          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <Field label="Auto-Drop HTTP Status Codes" hint="Optional: drop key permanently on e.g. 401,403">
              <Input
                value={form.drop_codes}
                onChange={(e) => setForm({ ...form, drop_codes: e.target.value })}
                placeholder="403"
              />
            </Field>
            <Field label="Auto-Drop Body Substring (optional)">
              <Input
                value={form.drop_message}
                onChange={(e) => setForm({ ...form, drop_message: e.target.value })}
                placeholder="account suspended"
              />
            </Field>
          </div>

          <div className="flex flex-wrap gap-6 pt-1 text-sm">
            <label className="flex items-center gap-2">
              <input
                type="checkbox"
                checked={form.model_allowlist}
                onChange={(e) => setForm({ ...form, model_allowlist: e.target.checked })}
              />
              Strict Model Allowlist
            </label>
            <label className="flex items-center gap-2">
              <input
                type="checkbox"
                checked={form.parse_usage}
                onChange={(e) => setForm({ ...form, parse_usage: e.target.checked })}
              />
              Parse Token Usage
            </label>
            <label className="flex items-center gap-2">
              <input
                type="checkbox"
                checked={form.enabled}
                onChange={(e) => setForm({ ...form, enabled: e.target.checked })}
              />
              Enabled
            </label>
          </div>

          <div className="flex justify-end gap-2 border-t border-[var(--border)] pt-4">
            <Button type="button" variant="outline" onClick={() => setModalOpen(false)}>
              Cancel
            </Button>
            <Button type="submit" disabled={saving}>
              {saving ? 'Saving…' : editing ? 'Save Changes' : 'Create Provider'}
            </Button>
          </div>
        </form>
      </Modal>
    </div>
  );
}
