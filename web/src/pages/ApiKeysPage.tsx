import { useEffect, useState } from 'react';
import {
  CheckCircle2,
  FlaskConical,
  KeyRound,
  Plus,
  RefreshCw,
  RotateCcw,
  Trash2,
  Wallet,
} from 'lucide-react';
import { api, type ProviderDTO, type ProviderKeyDTO } from '@/lib/api';
import { fmtRelative } from '@/lib/format';
import {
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

export function ApiKeysPage() {
  const { toast } = useToast();
  const [keys, setKeys] = useState<ProviderKeyDTO[]>([]);
  const [providers, setProviders] = useState<ProviderDTO[]>([]);
  const [filterProvider, setFilterProvider] = useState<string>('all');
  const [filterStatus, setFilterStatus] = useState<string>('all');
  const [loading, setLoading] = useState(true);

  const [addOpen, setAddOpen] = useState(false);
  const [targetProviderId, setTargetProviderId] = useState<string>('');
  const [rawKeys, setRawKeys] = useState('');
  const [aliasPrefix, setAliasPrefix] = useState('');
  const [weight, setWeight] = useState('1');
  const [maxConc, setMaxConc] = useState('');

  const [editKey, setEditKey] = useState<ProviderKeyDTO | null>(null);
  const [editAlias, setEditAlias] = useState('');
  const [editWeight, setEditWeight] = useState('1');
  const [editPriority, setEditPriority] = useState('0');
  const [editMaxConc, setEditMaxConc] = useState('');

  const load = async () => {
    setLoading(true);
    try {
      const [kRes, pRes] = await Promise.all([
        api.get<{ keys: ProviderKeyDTO[] }>('/keys'),
        api.get<{ providers: ProviderDTO[] }>('/providers'),
      ]);
      setKeys(kRes.keys);
      setProviders(pRes.providers);
      if (!targetProviderId && pRes.providers.length > 0) {
        setTargetProviderId(String(pRes.providers[0].id));
      }
    } catch (e) {
      toast((e as Error).message, 'error');
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void load();
  }, []);

  const filtered = keys.filter((k) => {
    if (filterProvider !== 'all' && String(k.provider_id) !== filterProvider) return false;
    if (filterStatus !== 'all' && k.status !== filterStatus) return false;
    return true;
  });

  const handleAddKeys = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!targetProviderId) return;
    try {
      const res = await api.post<{ added: number; duplicates: number }>(
        `/providers/${targetProviderId}/keys`,
        {
          keys: rawKeys,
          alias_prefix: aliasPrefix || undefined,
          weight: Number(weight) || 1,
          max_concurrency: maxConc.trim() ? Number(maxConc) : null,
        },
      );
      toast(`Added ${res.added} keys (${res.duplicates} duplicates skipped)`, 'success');
      setAddOpen(false);
      setRawKeys('');
      setAliasPrefix('');
      await load();
    } catch (err) {
      toast((err as Error).message, 'error');
    }
  };

  const handleSaveEdit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!editKey) return;
    try {
      await api.put(`/keys/${editKey.id}`, {
        alias: editAlias,
        weight: Number(editWeight) || 1,
        priority: Number(editPriority) || 0,
        max_concurrency: editMaxConc.trim() ? Number(editMaxConc) : null,
      });
      toast('Updated API key settings', 'success');
      setEditKey(null);
      await load();
    } catch (err) {
      toast((err as Error).message, 'error');
    }
  };

  const setKeyStatus = async (k: ProviderKeyDTO, status: 'active' | 'disabled') => {
    try {
      await api.put(`/keys/${k.id}`, { status });
      toast(`Key ${k.alias || k.key_hint} marked ${status}`, 'success');
      await load();
    } catch (e) {
      toast((e as Error).message, 'error');
    }
  };

  const testKey = async (k: ProviderKeyDTO) => {
    try {
      const res = await api.post<{ ok: boolean; ms: number; message: string }>(`/keys/${k.id}/test`);
      toast(`${k.alias || k.key_hint}: ${res.message} (${res.ms}ms)`, res.ok ? 'success' : 'error');
      await load();
    } catch (e) {
      toast((e as Error).message, 'error');
    }
  };

  const checkBalance = async (k: ProviderKeyDTO) => {
    try {
      const res = await api.post<{ supported: boolean; balance: number | null; error?: string }>(
        `/keys/${k.id}/check-balance`,
      );
      if (res.balance !== null) {
        toast(`Balance: $${res.balance.toFixed(4)}`, 'success');
      } else {
        toast(res.error || 'Balance endpoint not supported', 'info');
      }
      await load();
    } catch (e) {
      toast((e as Error).message, 'error');
    }
  };

  const recheckKey = async (k: ProviderKeyDTO) => {
    try {
      const res = await api.post<{ result: string; detail: string }>(`/keys/${k.id}/recheck`);
      toast(`Recheck: ${res.result} (${res.detail})`, res.result === 'reactivated' ? 'success' : 'info');
      await load();
    } catch (e) {
      toast((e as Error).message, 'error');
    }
  };

  const removeKey = async (k: ProviderKeyDTO) => {
    if (!confirm(`Delete API key ${k.alias || k.key_hint}?`)) return;
    try {
      await api.del(`/keys/${k.id}`);
      toast('Deleted API key', 'success');
      await load();
    } catch (e) {
      toast((e as Error).message, 'error');
    }
  };

  return (
    <div>
      <PageHeader
        title="Upstream API Keys"
        description="Manage encrypted provider credentials, concurrency caps, weights, cooldowns, balances, and recovery."
        actions={
          <>
            <Select value={filterProvider} onChange={(e) => setFilterProvider(e.target.value)}>
              <option value="all">All Providers</option>
              {providers.map((p) => (
                <option key={p.id} value={String(p.id)}>
                  {p.name}
                </option>
              ))}
            </Select>
            <Select value={filterStatus} onChange={(e) => setFilterStatus(e.target.value)}>
              <option value="all">All Statuses</option>
              <option value="active">Active</option>
              <option value="rate_limited">Rate Limited</option>
              <option value="exhausted">Exhausted</option>
              <option value="invalid">Invalid</option>
              <option value="disabled">Disabled</option>
            </Select>
            <Button variant="outline" onClick={() => void load()} disabled={loading}>
              <RefreshCw className={`h-4 w-4 ${loading ? 'animate-spin' : ''}`} />
            </Button>
            <Button onClick={() => setAddOpen(true)} disabled={providers.length === 0}>
              <Plus className="h-4 w-4" />
              Add Keys
            </Button>
          </>
        }
      />

      <Card className="overflow-hidden">
        <div className="overflow-x-auto">
          <table className="w-full text-left text-sm">
            <thead className="border-b border-[var(--border)] bg-[var(--surface-2)] text-xs text-[var(--muted)]">
              <tr>
                <th className="px-4 py-3">Provider / Key</th>
                <th className="px-4 py-3">Status</th>
                <th className="px-4 py-3">Prio / Wt / Conc</th>
                <th className="px-4 py-3">Balance</th>
                <th className="px-4 py-3">Details</th>
                <th className="px-4 py-3 text-right">Actions</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-[var(--border)]">
              {filtered.length === 0 ? (
                <tr>
                  <td colSpan={6} className="px-4 py-8 text-center text-[var(--muted)]">
                    <KeyRound className="mx-auto mb-2 h-6 w-6 opacity-50" />
                    No API keys match the current filter.
                  </td>
                </tr>
              ) : (
                filtered.map((k) => (
                  <tr key={k.id} className="hover:bg-[var(--surface-2)]/50">
                    <td className="px-4 py-3">
                      <div className="font-medium">{k.provider_name ?? `#${k.provider_id}`}</div>
                      <div className="font-mono text-xs text-[var(--muted)]">
                        {k.alias ? `${k.alias} (${k.key_hint})` : k.key_hint}
                      </div>
                    </td>
                    <td className="px-4 py-3">
                      <StatusBadge status={k.status} />
                      {(k.in_flight ?? 0) > 0 && (
                        <div className="mt-1 text-[11px] text-blue-500">{k.in_flight} in-flight</div>
                      )}
                    </td>
                    <td className="px-4 py-3 font-mono text-xs">
                      P{k.priority} · W{k.weight} · {k.max_concurrency ?? '∞'}
                    </td>
                    <td className="px-4 py-3 font-mono text-xs">
                      {k.balance !== null ? `$${k.balance.toFixed(3)}` : '—'}
                      {k.balance_checked_at && (
                        <div className="text-[11px] text-[var(--muted)]">{fmtRelative(k.balance_checked_at)}</div>
                      )}
                    </td>
                    <td className="px-4 py-3 max-w-xs text-xs text-[var(--muted)]">
                      {k.status_code && <span className="font-mono text-red-500">HTTP {k.status_code} · </span>}
                      <span className="line-clamp-2">{k.status_reason ?? 'Healthy'}</span>
                      {k.cooldown_until && k.status === 'rate_limited' && (
                        <div>Cooldown ends {fmtRelative(k.cooldown_until)}</div>
                      )}
                    </td>
                    <td className="px-4 py-3">
                      <div className="flex items-center justify-end gap-1">
                        <Button variant="outline" size="sm" onClick={() => void testKey(k)} title="1-token live test">
                          <FlaskConical className="h-3.5 w-3.5" />
                        </Button>
                        <Button variant="outline" size="sm" onClick={() => void checkBalance(k)} title="Check balance">
                          <Wallet className="h-3.5 w-3.5" />
                        </Button>
                        {k.status === 'exhausted' && (
                          <Button variant="outline" size="sm" onClick={() => void recheckKey(k)} title="Recheck exhausted">
                            <RotateCcw className="h-3.5 w-3.5" />
                          </Button>
                        )}
                        {k.status !== 'active' ? (
                          <Button variant="outline" size="sm" onClick={() => void setKeyStatus(k, 'active')}>
                            <CheckCircle2 className="h-3.5 w-3.5 text-emerald-500" />
                            Enable
                          </Button>
                        ) : (
                          <Button variant="outline" size="sm" onClick={() => void setKeyStatus(k, 'disabled')}>
                            Disable
                          </Button>
                        )}
                        <Button
                          variant="ghost"
                          size="sm"
                          onClick={() => {
                            setEditKey(k);
                            setEditAlias(k.alias);
                            setEditWeight(String(k.weight));
                            setEditPriority(String(k.priority));
                            setEditMaxConc(k.max_concurrency !== null ? String(k.max_concurrency) : '');
                          }}
                        >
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

      <Modal open={addOpen} onClose={() => setAddOpen(false)} title="Add Upstream API Keys">
        <form onSubmit={handleAddKeys} className="space-y-4">
          <Field label="Provider">
            <Select value={targetProviderId} onChange={(e) => setTargetProviderId(e.target.value)}>
              {providers.map((p) => (
                <option key={p.id} value={String(p.id)}>
                  {p.name}
                </option>
              ))}
            </Select>
          </Field>
          <Field label="API Keys (one per line or comma-separated)">
            <Textarea
              required
              rows={5}
              value={rawKeys}
              onChange={(e) => setRawKeys(e.target.value)}
              placeholder="sk-..."
              className="font-mono text-xs"
            />
          </Field>
          <div className="grid grid-cols-3 gap-3">
            <Field label="Alias Prefix">
              <Input value={aliasPrefix} onChange={(e) => setAliasPrefix(e.target.value)} placeholder="prod" />
            </Field>
            <Field label="Weight">
              <Input type="number" min={1} value={weight} onChange={(e) => setWeight(e.target.value)} />
            </Field>
            <Field label="Max Concurrency">
              <Input type="number" min={0} value={maxConc} onChange={(e) => setMaxConc(e.target.value)} placeholder="inherit" />
            </Field>
          </div>
          <div className="flex justify-end gap-2 pt-2">
            <Button type="button" variant="outline" onClick={() => setAddOpen(false)}>
              Cancel
            </Button>
            <Button type="submit">Encrypt & Add Keys</Button>
          </div>
        </form>
      </Modal>

      <Modal open={!!editKey} onClose={() => setEditKey(null)} title="Edit API Key Settings" maxWidth="max-w-md">
        <form onSubmit={handleSaveEdit} className="space-y-4">
          <Field label="Alias">
            <Input value={editAlias} onChange={(e) => setEditAlias(e.target.value)} />
          </Field>
          <div className="grid grid-cols-3 gap-3">
            <Field label="Priority">
              <Input type="number" value={editPriority} onChange={(e) => setEditPriority(e.target.value)} />
            </Field>
            <Field label="Weight">
              <Input type="number" min={1} value={editWeight} onChange={(e) => setEditWeight(e.target.value)} />
            </Field>
            <Field label="Max Conc">
              <Input type="number" min={0} value={editMaxConc} onChange={(e) => setEditMaxConc(e.target.value)} placeholder="inherit" />
            </Field>
          </div>
          <div className="flex justify-end gap-2 pt-2">
            <Button type="button" variant="outline" onClick={() => setEditKey(null)}>
              Cancel
            </Button>
            <Button type="submit">Save</Button>
          </div>
        </form>
      </Modal>
    </div>
  );
}
