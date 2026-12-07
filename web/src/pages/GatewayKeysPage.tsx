import { useEffect, useState } from 'react';
import { Key, Plus, Trash2 } from 'lucide-react';
import { api, type GatewayKeyDTO, type RouteDTO } from '@/lib/api';
import { fmtRelative } from '@/lib/format';
import {
  Badge,
  Button,
  Card,
  CopyButton,
  Field,
  Input,
  Modal,
  PageHeader,
  Select,
  StatusBadge,
  useToast,
} from '@/components/ui';

export function GatewayKeysPage() {
  const { toast } = useToast();
  const [keys, setKeys] = useState<GatewayKeyDTO[]>([]);
  const [routes, setRoutes] = useState<RouteDTO[]>([]);
  const [newKeySecret, setNewKeySecret] = useState<string | null>(null);
  const [modalOpen, setModalOpen] = useState(false);
  const [editing, setEditing] = useState<GatewayKeyDTO | null>(null);

  const [name, setName] = useState('');
  const [routeId, setRouteId] = useState('');
  const [rpmLimit, setRpmLimit] = useState('');
  const [maxConc, setMaxConc] = useState('');
  const [enabled, setEnabled] = useState(true);

  const origin = window.location.origin;

  const load = async () => {
    try {
      const [kRes, rRes] = await Promise.all([
        api.get<{ keys: GatewayKeyDTO[] }>('/gateway-keys'),
        api.get<{ routes: RouteDTO[] }>('/routes'),
      ]);
      setKeys(kRes.keys);
      setRoutes(rRes.routes);
    } catch (e) {
      toast((e as Error).message, 'error');
    }
  };

  useEffect(() => {
    void load();
  }, []);

  const routeMap = new Map(routes.map((r) => [r.id, r.name]));

  const openCreate = () => {
    setEditing(null);
    setName('');
    setRouteId('');
    setRpmLimit('');
    setMaxConc('');
    setEnabled(true);
    setModalOpen(true);
  };

  const openEdit = (k: GatewayKeyDTO) => {
    setEditing(k);
    setName(k.name);
    setRouteId(k.route_id ? String(k.route_id) : '');
    setRpmLimit(k.rpm_limit ? String(k.rpm_limit) : '');
    setMaxConc(k.max_concurrency ? String(k.max_concurrency) : '');
    setEnabled(k.enabled);
    setModalOpen(true);
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const payload = {
      name,
      route_id: routeId ? Number(routeId) : null,
      rpm_limit: rpmLimit.trim() ? Number(rpmLimit) : null,
      max_concurrency: maxConc.trim() ? Number(maxConc) : null,
      enabled,
    };
    try {
      if (editing) {
        await api.put(`/gateway-keys/${editing.id}`, payload);
        toast(`Updated gateway key "${name}"`, 'success');
      } else {
        const res = await api.post<{ key: string }>('/gateway-keys', payload);
        setNewKeySecret(res.key);
        toast(`Created gateway key "${name}" — copy it now!`, 'success');
      }
      setModalOpen(false);
      await load();
    } catch (err) {
      toast((err as Error).message, 'error');
    }
  };

  const removeKey = async (k: GatewayKeyDTO) => {
    if (!confirm(`Revoke and delete gateway key "${k.name}"?`)) return;
    try {
      await api.del(`/gateway-keys/${k.id}`);
      toast('Gateway key deleted', 'success');
      await load();
    } catch (e) {
      toast((e as Error).message, 'error');
    }
  };

  const sampleKey = newKeySecret ?? 'sk-gw-your-gateway-key';
  const claudeSnippet = `export ANTHROPIC_BASE_URL="${origin}"\nexport ANTHROPIC_AUTH_TOKEN="${sampleKey}"`;
  const codexSnippet = `model_provider = "gateway"\n\n[model_providers.gateway]\nname = "AI Relay Gateway"\nbase_url = "${origin}/v1"\nenv_key = "GATEWAY_KEY"\nwire_api = "responses"\n\n# export GATEWAY_KEY="${sampleKey}"`;
  const openaiSnippet = `export OPENAI_BASE_URL="${origin}/v1"\nexport OPENAI_API_KEY="${sampleKey}"`;

  return (
    <div>
      <PageHeader
        title="Gateway Keys"
        description="Issue SHA-256 hashed client tokens (sk-gw-…) with optional route bindings and rate limits."
        actions={
          <Button onClick={openCreate}>
            <Plus className="h-4 w-4" />
            Create Gateway Key
          </Button>
        }
      />

      {newKeySecret && (
        <Card className="mb-6 border-emerald-500/40 bg-emerald-500/5 p-4">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div>
              <div className="text-sm font-semibold text-emerald-600 dark:text-emerald-400">
                New Gateway Key Created (shown once)
              </div>
              <code className="mt-1 block break-all text-xs font-mono">{newKeySecret}</code>
            </div>
            <CopyButton value={newKeySecret} label="Copy Key" />
          </div>
        </Card>
      )}

      <Card className="overflow-hidden">
        <div className="overflow-x-auto">
          <table className="w-full text-left text-sm">
            <thead className="border-b border-[var(--border)] bg-[var(--surface-2)] text-xs text-[var(--muted)]">
              <tr>
                <th className="px-4 py-3">Name</th>
                <th className="px-4 py-3">Prefix</th>
                <th className="px-4 py-3">Route Binding</th>
                <th className="px-4 py-3">Limits</th>
                <th className="px-4 py-3">Status / Last Used</th>
                <th className="px-4 py-3 text-right">Actions</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-[var(--border)]">
              {keys.length === 0 ? (
                <tr>
                  <td colSpan={6} className="px-4 py-8 text-center text-[var(--muted)]">
                    <Key className="mx-auto mb-2 h-6 w-6 opacity-50" />
                    No gateway keys created yet.
                  </td>
                </tr>
              ) : (
                keys.map((k) => (
                  <tr key={k.id} className="hover:bg-[var(--surface-2)]/50">
                    <td className="px-4 py-3 font-medium">{k.name}</td>
                    <td className="px-4 py-3 font-mono text-xs">{k.key_prefix}…</td>
                    <td className="px-4 py-3">
                      {k.route_id ? (
                        <Badge tone="info">{routeMap.get(k.route_id) ?? `Route #${k.route_id}`}</Badge>
                      ) : (
                        <Badge tone="neutral">Auto (model pattern)</Badge>
                      )}
                    </td>
                    <td className="px-4 py-3 font-mono text-xs text-[var(--muted)]">
                      {k.rpm_limit ? `${k.rpm_limit} rpm` : '∞ rpm'} ·{' '}
                      {k.max_concurrency ? `${k.max_concurrency} conc` : '∞ conc'}
                    </td>
                    <td className="px-4 py-3">
                      <div className="flex items-center gap-2">
                        <StatusBadge status={k.enabled ? 'active' : 'disabled'} />
                        <span className="text-xs text-[var(--muted)]">{fmtRelative(k.last_used_at)}</span>
                      </div>
                    </td>
                    <td className="px-4 py-3 text-right">
                      <div className="flex justify-end gap-1.5">
                        <Button variant="outline" size="sm" onClick={() => openEdit(k)}>
                          Edit
                        </Button>
                        <Button variant="ghost" size="icon" onClick={() => void removeKey(k)}>
                          <Trash2 className="h-4 w-4 text-red-500" />
                        </Button>
                      </div>
                    </td>
                  </tr>
                ))
              )}
            </tbody>
          </table>
        </div>
      </Card>

      {/* Client Snippets */}
      <div className="mt-6 grid grid-cols-1 gap-4 lg:grid-cols-3">
        <SnippetCard title="Claude Code / Anthropic SDK" code={claudeSnippet} />
        <SnippetCard title="OpenAI Codex CLI (Responses API)" code={codexSnippet} />
        <SnippetCard title="OpenAI SDK / OpenCode" code={openaiSnippet} />
      </div>

      <Modal
        open={modalOpen}
        onClose={() => setModalOpen(false)}
        title={editing ? `Edit Gateway Key — ${editing.name}` : 'Create Gateway Key'}
        maxWidth="max-w-md"
      >
        <form onSubmit={handleSubmit} className="space-y-4">
          <Field label="Key Name">
            <Input required value={name} onChange={(e) => setName(e.target.value)} placeholder="laptop-claude-code" />
          </Field>
          <Field label="Route Binding" hint="Leave on Auto to resolve route by model pattern.">
            <Select value={routeId} onChange={(e) => setRouteId(e.target.value)}>
              <option value="">Auto (match by model pattern → default)</option>
              {routes.map((r) => (
                <option key={r.id} value={String(r.id)}>
                  {r.name} {r.is_default ? '(default)' : ''}
                </option>
              ))}
            </Select>
          </Field>
          <div className="grid grid-cols-2 gap-3">
            <Field label="Rate Limit (RPM)">
              <Input type="number" min={1} value={rpmLimit} onChange={(e) => setRpmLimit(e.target.value)} placeholder="unlimited" />
            </Field>
            <Field label="Max Concurrency">
              <Input type="number" min={1} value={maxConc} onChange={(e) => setMaxConc(e.target.value)} placeholder="unlimited" />
            </Field>
          </div>
          {editing && (
            <label className="flex items-center gap-2 text-sm">
              <input type="checkbox" checked={enabled} onChange={(e) => setEnabled(e.target.checked)} />
              Enabled
            </label>
          )}
          <div className="flex justify-end gap-2 pt-2">
            <Button type="button" variant="outline" onClick={() => setModalOpen(false)}>
              Cancel
            </Button>
            <Button type="submit">{editing ? 'Save' : 'Generate Key'}</Button>
          </div>
        </form>
      </Modal>
    </div>
  );
}

function SnippetCard({ title, code }: { title: string; code: string }) {
  return (
    <Card className="p-4">
      <div className="mb-2 flex items-center justify-between gap-2">
        <span className="text-xs font-semibold">{title}</span>
        <CopyButton value={code} />
      </div>
      <pre className="overflow-x-auto rounded-lg bg-[var(--bg)] p-3 text-xs font-mono text-[var(--muted)]">
        {code}
      </pre>
    </Card>
  );
}
