import { useEffect, useState } from 'react';
import { ArrowDown, ArrowUp, GitBranch, Plus, Trash2 } from 'lucide-react';
import { api, type ProviderDTO, type RouteDTO } from '@/lib/api';
import {
  Badge,
  Button,
  Card,
  Field,
  Input,
  Modal,
  PageHeader,
  Textarea,
  useToast,
} from '@/components/ui';

export function RoutesPage() {
  const { toast } = useToast();
  const [routes, setRoutes] = useState<RouteDTO[]>([]);
  const [providers, setProviders] = useState<ProviderDTO[]>([]);
  const [modalOpen, setModalOpen] = useState(false);
  const [editing, setEditing] = useState<RouteDTO | null>(null);

  const [name, setName] = useState('');
  const [patternsText, setPatternsText] = useState('');
  const [position, setPosition] = useState('10');
  const [providerIds, setProviderIds] = useState<number[]>([]);

  const load = async () => {
    try {
      const [rRes, pRes] = await Promise.all([
        api.get<{ routes: RouteDTO[] }>('/routes'),
        api.get<{ providers: ProviderDTO[] }>('/providers'),
      ]);
      setRoutes(rRes.routes);
      setProviders(pRes.providers);
    } catch (e) {
      toast((e as Error).message, 'error');
    }
  };

  useEffect(() => {
    void load();
  }, []);

  const providerMap = new Map(providers.map((p) => [p.id, p]));

  const openCreate = () => {
    setEditing(null);
    setName('');
    setPatternsText('');
    setPosition('10');
    setProviderIds([]);
    setModalOpen(true);
  };

  const openEdit = (r: RouteDTO) => {
    setEditing(r);
    setName(r.name);
    setPatternsText(r.model_patterns.join('\n'));
    setPosition(String(r.position));
    setProviderIds([...r.provider_ids]);
    setModalOpen(true);
  };

  const addProviderToChain = (pid: number) => {
    if (!providerIds.includes(pid)) setProviderIds([...providerIds, pid]);
  };

  const moveProvider = (idx: number, delta: number) => {
    const next = [...providerIds];
    const target = idx + delta;
    if (target < 0 || target >= next.length) return;
    [next[idx], next[target]] = [next[target], next[idx]];
    setProviderIds(next);
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const payload = {
      name,
      model_patterns: patternsText
        .split(/[\n,]/)
        .map((s) => s.trim())
        .filter(Boolean),
      position: Number(position) || 0,
      provider_ids: providerIds,
    };
    try {
      if (editing) {
        await api.put(`/routes/${editing.id}`, payload);
        toast(`Updated route "${name}"`, 'success');
      } else {
        await api.post('/routes', payload);
        toast(`Created route "${name}"`, 'success');
      }
      setModalOpen(false);
      await load();
    } catch (err) {
      toast((err as Error).message, 'error');
    }
  };

  const deleteRoute = async (r: RouteDTO) => {
    if (!confirm(`Delete route "${r.name}"?`)) return;
    try {
      await api.del(`/routes/${r.id}`);
      toast(`Deleted route "${r.name}"`, 'success');
      await load();
    } catch (e) {
      toast((e as Error).message, 'error');
    }
  };

  return (
    <div>
      <PageHeader
        title="Routing & Failover Chains"
        description="Precedence: 1) Gateway key binding → 2) First matching model glob pattern (by position) → 3) Default route."
        actions={
          <Button onClick={openCreate}>
            <Plus className="h-4 w-4" />
            Add Route
          </Button>
        }
      />

      <div className="space-y-4">
        {routes.map((r) => (
          <Card key={r.id} className="p-5">
            <div className="flex flex-wrap items-start justify-between gap-4">
              <div>
                <div className="flex items-center gap-2">
                  <GitBranch className="h-4 w-4 text-[var(--accent)]" />
                  <h3 className="text-base font-semibold">{r.name}</h3>
                  {r.is_default && <Badge tone="info">default</Badge>}
                  <Badge tone="neutral">pos {r.position}</Badge>
                </div>
                <div className="mt-2 flex flex-wrap items-center gap-1.5 text-xs">
                  <span className="text-[var(--muted)]">Patterns:</span>
                  {r.is_default ? (
                    <Badge tone="neutral">catch-all fallback</Badge>
                  ) : r.model_patterns.length === 0 ? (
                    <Badge tone="neutral">explicit key binding only</Badge>
                  ) : (
                    r.model_patterns.map((pat) => (
                      <code key={pat} className="rounded bg-[var(--surface-2)] px-1.5 py-0.5 font-mono">
                        {pat}
                      </code>
                    ))
                  )}
                </div>
                <div className="mt-3 flex flex-wrap items-center gap-2 text-xs">
                  <span className="text-[var(--muted)]">Failover chain:</span>
                  {r.provider_ids.length === 0 ? (
                    <span className="text-amber-500">No providers attached</span>
                  ) : (
                    r.provider_ids.map((pid, idx) => (
                      <span key={pid} className="inline-flex items-center gap-1.5">
                        {idx > 0 && <span className="text-[var(--muted)]">→</span>}
                        <Badge tone={providerMap.get(pid)?.enabled ? 'success' : 'neutral'}>
                          {idx + 1}. {providerMap.get(pid)?.name ?? `#${pid}`}
                        </Badge>
                      </span>
                    ))
                  )}
                </div>
              </div>
              <div className="flex items-center gap-2">
                <Button variant="outline" size="sm" onClick={() => openEdit(r)}>
                  Edit
                </Button>
                {!r.is_default && (
                  <Button variant="ghost" size="icon" onClick={() => void deleteRoute(r)}>
                    <Trash2 className="h-4 w-4 text-red-500" />
                  </Button>
                )}
              </div>
            </div>
          </Card>
        ))}
      </div>

      <Modal
        open={modalOpen}
        onClose={() => setModalOpen(false)}
        title={editing ? `Edit Route — ${editing.name}` : 'Create Route'}
      >
        <form onSubmit={handleSubmit} className="space-y-4">
          <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
            <div className="sm:col-span-2">
              <Field label="Route Name">
                <Input required value={name} onChange={(e) => setName(e.target.value)} placeholder="claude-premium" />
              </Field>
            </div>
            <Field label="Position (lower first)">
              <Input type="number" value={position} onChange={(e) => setPosition(e.target.value)} />
            </Field>
          </div>

          {!editing?.is_default && (
            <Field label="Model Glob Patterns (one per line)" hint="Examples: claude-*, gpt-4*, o3-*">
              <Textarea
                rows={3}
                value={patternsText}
                onChange={(e) => setPatternsText(e.target.value)}
                placeholder="claude-*"
                className="font-mono text-xs"
              />
            </Field>
          )}

          <div>
            <div className="mb-2 text-sm font-medium">Ordered Provider Failover Chain</div>
            <div className="space-y-2 rounded-lg border border-[var(--border)] bg-[var(--bg)] p-3">
              {providerIds.length === 0 ? (
                <div className="text-xs text-[var(--muted)]">Click providers below to add to failover chain.</div>
              ) : (
                providerIds.map((pid, idx) => (
                  <div
                    key={pid}
                    className="flex items-center justify-between rounded-md border border-[var(--border)] bg-[var(--surface)] px-3 py-2 text-sm"
                  >
                    <span>
                      <span className="mr-2 font-mono text-xs text-[var(--muted)]">#{idx + 1}</span>
                      {providerMap.get(pid)?.name ?? `Provider #${pid}`}
                    </span>
                    <div className="flex items-center gap-1">
                      <Button type="button" variant="ghost" size="icon" onClick={() => moveProvider(idx, -1)}>
                        <ArrowUp className="h-3.5 w-3.5" />
                      </Button>
                      <Button type="button" variant="ghost" size="icon" onClick={() => moveProvider(idx, 1)}>
                        <ArrowDown className="h-3.5 w-3.5" />
                      </Button>
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon"
                        onClick={() => setProviderIds(providerIds.filter((id) => id !== pid))}
                      >
                        <Trash2 className="h-3.5 w-3.5 text-red-500" />
                      </Button>
                    </div>
                  </div>
                ))
              )}
            </div>
            <div className="mt-2 flex flex-wrap gap-1.5">
              {providers
                .filter((p) => !providerIds.includes(p.id))
                .map((p) => (
                  <Button key={p.id} type="button" variant="outline" size="sm" onClick={() => addProviderToChain(p.id)}>
                    <Plus className="h-3 w-3" />
                    {p.name}
                  </Button>
                ))}
            </div>
          </div>

          <div className="flex justify-end gap-2 border-t border-[var(--border)] pt-4">
            <Button type="button" variant="outline" onClick={() => setModalOpen(false)}>
              Cancel
            </Button>
            <Button type="submit">{editing ? 'Save Route' : 'Create Route'}</Button>
          </div>
        </form>
      </Modal>
    </div>
  );
}
