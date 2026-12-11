import { useEffect, useState } from 'react';
import { Box, CloudDownload, Coins, Plus, RefreshCw } from 'lucide-react';
import {
  api,
  type ModelPriceResolutionDTO,
  type PriceDTO,
  type ProviderDTO,
} from '@/lib/api';
import { fmtRelative } from '@/lib/format';
import {
  Badge,
  Button,
  Card,
  Field,
  Input,
  Modal,
  PageHeader,
  Select,
  useToast,
} from '@/components/ui';

function picoToUsdPerMillion(pico: number | null): string {
  if (pico === null || pico === undefined) return '—';
  return `$${(pico / 1_000_000).toFixed(3)}`;
}

function usdPerMillionToPico(input: string): number | null {
  const t = input.trim();
  if (!t) return null;
  const n = Number(t);
  if (!Number.isFinite(n) || n < 0) return null;
  return Math.round(n * 1_000_000);
}

export function ModelsPricingPage() {
  const { toast } = useToast();
  const [tab, setTab] = useState<'models' | 'pricing'>('models');
  const [providers, setProviders] = useState<ProviderDTO[]>([]);
  const [prices, setPrices] = useState<PriceDTO[]>([]);
  const [syncedAt, setSyncedAt] = useState<number | null>(null);
  const [syncSource, setSyncSource] = useState<'litellm' | 'openrouter'>('litellm');
  const [includePopular, setIncludePopular] = useState(true);
  const [syncing, setSyncing] = useState(false);
  const [resolutions, setResolutions] = useState<ModelPriceResolutionDTO[]>([]);
  const [search, setSearch] = useState('');
  const [loading, setLoading] = useState(true);

  const [priceModalOpen, setPriceModalOpen] = useState(false);
  const [modelName, setModelName] = useState('');
  const [inputRate, setInputRate] = useState('');
  const [outputRate, setOutputRate] = useState('');
  const [cacheReadRate, setCacheReadRate] = useState('');
  const [cacheWriteRate, setCacheWriteRate] = useState('');

  const load = async () => {
    setLoading(true);
    try {
      const [pRes, prRes, modRes] = await Promise.all([
        api.get<{ providers: ProviderDTO[] }>('/providers'),
        api.get<{ prices: PriceDTO[]; synced_at?: number | null; sync_source?: string | null }>('/prices'),
        api.get<{ models: ModelPriceResolutionDTO[] }>('/prices/models'),
      ]);
      setProviders(pRes.providers);
      setPrices(prRes.prices);
      setSyncedAt(prRes.synced_at ?? null);
      if (prRes.sync_source === 'openrouter' || prRes.sync_source === 'litellm') {
        setSyncSource(prRes.sync_source);
      }
      setResolutions(modRes.models);
    } catch (e) {
      toast((e as Error).message, 'error');
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void load();
  }, []);

  // Build merged catalog
  const modelProviders = new Map<string, string[]>();
  for (const p of providers) {
    if (!p.enabled) continue;
    for (const m of p.models) {
      const list = modelProviders.get(m) ?? [];
      list.push(p.name);
      modelProviders.set(m, list);
    }
  }
  const mergedModels = [...modelProviders.entries()]
    .filter(([m]) => !search.trim() || m.toLowerCase().includes(search.toLowerCase()))
    .sort((a, b) => a[0].localeCompare(b[0]));

  const handleAutoSync = async () => {
    setSyncing(true);
    try {
      const res = await api.post<{
        source: string;
        synced: number;
        total_catalog_entries: number;
      }>('/prices/sync', {
        source: syncSource,
        include_popular: includePopular,
      });
      toast(
        `Synced ${res.synced} model prices from ${res.source} (${res.total_catalog_entries.toLocaleString()} catalog entries scanned)`,
        'success',
      );
      await load();
    } catch (err) {
      toast((err as Error).message, 'error');
    } finally {
      setSyncing(false);
    }
  };

  const handleSavePrice = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await api.post('/prices/import', {
        prices: [
          {
            model: modelName.trim(),
            base: {
              input: usdPerMillionToPico(inputRate),
              output: usdPerMillionToPico(outputRate),
              cache_read: usdPerMillionToPico(cacheReadRate),
              cache_write: usdPerMillionToPico(cacheWriteRate),
            },
          },
        ],
      });
      toast(`Saved pricing for "${modelName.trim()}"`, 'success');
      setPriceModalOpen(false);
      await load();
    } catch (err) {
      toast((err as Error).message, 'error');
    }
  };

  return (
    <div>
      <PageHeader
        title="Models & Pricing Catalog"
        description="Inspect discovered models, per-provider model mappings, and exact nanodollar token pricing rates."
        actions={
          <>
            <div className="flex rounded-lg border border-[var(--border)] bg-[var(--surface)] p-0.5">
              <button
                onClick={() => setTab('models')}
                className={`rounded-md px-3 py-1 text-xs font-medium cursor-pointer ${
                  tab === 'models' ? 'bg-[var(--accent)] text-white' : 'text-[var(--muted)]'
                }`}
              >
                Models ({mergedModels.length})
              </button>
              <button
                onClick={() => setTab('pricing')}
                className={`rounded-md px-3 py-1 text-xs font-medium cursor-pointer ${
                  tab === 'pricing' ? 'bg-[var(--accent)] text-white' : 'text-[var(--muted)]'
                }`}
              >
                Pricing ({prices.length})
              </button>
            </div>
            <Button variant="outline" onClick={() => void load()} disabled={loading}>
              <RefreshCw className={`h-4 w-4 ${loading ? 'animate-spin' : ''}`} />
            </Button>
            {tab === 'pricing' && (
              <Button
                onClick={() => {
                  setModelName('');
                  setInputRate('');
                  setOutputRate('');
                  setCacheReadRate('');
                  setCacheWriteRate('');
                  setPriceModalOpen(true);
                }}
              >
                <Plus className="h-4 w-4" />
                Add Model Price
              </Button>
            )}
          </>
        }
      />

      {tab === 'models' ? (
        <div className="space-y-6">
          <div className="max-w-sm">
            <Input
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Filter discovered models…"
            />
          </div>
          <Card className="overflow-hidden">
            <div className="overflow-x-auto">
              <table className="w-full text-left text-sm">
                <thead className="border-b border-[var(--border)] bg-[var(--surface-2)] text-xs text-[var(--muted)]">
                  <tr>
                    <th className="px-4 py-3">Model ID</th>
                    <th className="px-4 py-3">Available Providers</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-[var(--border)]">
                  {mergedModels.length === 0 ? (
                    <tr>
                      <td colSpan={2} className="px-4 py-8 text-center text-[var(--muted)]">
                        <Box className="mx-auto mb-2 h-6 w-6 opacity-50" />
                        No models discovered yet. Click &ldquo;Models&rdquo; on any provider to fetch its catalog.
                      </td>
                    </tr>
                  ) : (
                    mergedModels.map(([model, provs]) => (
                      <tr key={model} className="hover:bg-[var(--surface-2)]/50">
                        <td className="px-4 py-2.5 font-mono text-xs">{model}</td>
                        <td className="px-4 py-2.5">
                          <div className="flex flex-wrap gap-1.5">
                            {provs.map((name) => (
                              <Badge key={name} tone="info">
                                {name}
                              </Badge>
                            ))}
                          </div>
                        </td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          </Card>

          <Card className="p-5">
            <h3 className="mb-3 text-sm font-semibold">Active Model Mappings</h3>
            <div className="space-y-2 text-xs">
              {providers.filter((p) => Object.keys(p.model_map).length > 0).length === 0 ? (
                <p className="text-[var(--muted)]">No model mappings configured on any provider.</p>
              ) : (
                providers
                  .filter((p) => Object.keys(p.model_map).length > 0)
                  .map((p) => (
                    <div key={p.id} className="rounded-lg border border-[var(--border)] bg-[var(--bg)] p-3">
                      <div className="font-semibold mb-1.5">{p.name}</div>
                      <div className="grid grid-cols-1 gap-1 sm:grid-cols-2">
                        {Object.entries(p.model_map).map(([from, to]) => (
                          <div key={from} className="font-mono text-[var(--muted)]">
                            <span className="text-[var(--fg)]">{from}</span> →{' '}
                            <span className="text-[var(--accent)]">{to}</span>
                          </div>
                        ))}
                      </div>
                    </div>
                  ))
              )}
            </div>
          </Card>
        </div>
      ) : (
        <div className="space-y-6">
          <Card className="p-4">
            <div className="flex flex-wrap items-center justify-between gap-4">
              <div>
                <div className="flex items-center gap-2 text-sm font-semibold">
                  <CloudDownload className="h-4 w-4 text-[var(--accent)]" />
                  Automated Model Pricing Sync
                </div>
                <p className="mt-0.5 text-xs text-[var(--muted)]">
                  Automatically fetches current token &amp; cache rates for your discovered models (also runs daily in the background). Manual overrides are preserved.
                  {syncedAt ? ` Last synced ${fmtRelative(syncedAt)}.` : ''}
                </p>
              </div>
              <div className="flex flex-wrap items-center gap-2.5">
                <Select
                  value={syncSource}
                  onChange={(e) => setSyncSource(e.target.value as 'litellm' | 'openrouter')}
                >
                  <option value="litellm">LiteLLM Catalog (recommended)</option>
                  <option value="openrouter">OpenRouter Live Catalog</option>
                </Select>
                <label className="flex items-center gap-1.5 text-xs text-[var(--muted)]">
                  <input
                    type="checkbox"
                    checked={includePopular}
                    onChange={(e) => setIncludePopular(e.target.checked)}
                  />
                  Include flagship models
                </label>
                <Button onClick={() => void handleAutoSync()} disabled={syncing}>
                  <CloudDownload className={`h-4 w-4 ${syncing ? 'animate-pulse' : ''}`} />
                  {syncing ? 'Syncing…' : 'Sync Prices Now'}
                </Button>
              </div>
            </div>
          </Card>

          <Card className="overflow-hidden">
            <div className="overflow-x-auto">
              <table className="w-full text-left text-sm">
                <thead className="border-b border-[var(--border)] bg-[var(--surface-2)] text-xs text-[var(--muted)]">
                  <tr>
                    <th className="px-4 py-3">Model</th>
                    <th className="px-4 py-3">Input / 1M</th>
                    <th className="px-4 py-3">Output / 1M</th>
                    <th className="px-4 py-3">Cache Read / 1M</th>
                    <th className="px-4 py-3">Cache Write / 1M</th>
                    <th className="px-4 py-3 text-right">Edit</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-[var(--border)]">
                  {prices.length === 0 ? (
                    <tr>
                      <td colSpan={6} className="px-4 py-8 text-center text-[var(--muted)]">
                        <Coins className="mx-auto mb-2 h-6 w-6 opacity-50" />
                        No model prices configured yet. Add model prices to enable automatic cost tracking.
                      </td>
                    </tr>
                  ) : (
                    prices.map((p) => (
                      <tr key={p.model} className="hover:bg-[var(--surface-2)]/50">
                        <td className="px-4 py-2.5 font-mono text-xs">{p.model}</td>
                        <td className="px-4 py-2.5 font-mono text-xs">{picoToUsdPerMillion(p.effective_base.input)}</td>
                        <td className="px-4 py-2.5 font-mono text-xs">{picoToUsdPerMillion(p.effective_base.output)}</td>
                        <td className="px-4 py-2.5 font-mono text-xs">{picoToUsdPerMillion(p.effective_base.cache_read)}</td>
                        <td className="px-4 py-2.5 font-mono text-xs">{picoToUsdPerMillion(p.effective_base.cache_write)}</td>
                        <td className="px-4 py-2.5 text-right">
                          <Button
                            variant="outline"
                            size="sm"
                            onClick={() => {
                              setModelName(p.model);
                              setInputRate(
                                p.effective_base.input !== null ? String(p.effective_base.input / 1_000_000) : '',
                              );
                              setOutputRate(
                                p.effective_base.output !== null ? String(p.effective_base.output / 1_000_000) : '',
                              );
                              setCacheReadRate(
                                p.effective_base.cache_read !== null
                                  ? String(p.effective_base.cache_read / 1_000_000)
                                  : '',
                              );
                              setCacheWriteRate(
                                p.effective_base.cache_write !== null
                                  ? String(p.effective_base.cache_write / 1_000_000)
                                  : '',
                              );
                              setPriceModalOpen(true);
                            }}
                          >
                            Edit
                          </Button>
                        </td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          </Card>

          {resolutions.length > 0 && (
            <Card className="p-5">
              <h3 className="mb-3 text-sm font-semibold">Observed Upstream Model Price Resolution</h3>
              <div className="grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-3">
                {resolutions.map((r) => (
                  <div
                    key={r.upstream_model}
                    className="flex items-center justify-between rounded-lg border border-[var(--border)] bg-[var(--bg)] px-3 py-2 text-xs"
                  >
                    <span className="font-mono truncate mr-2">{r.upstream_model}</span>
                    <Badge tone={r.match_type === 'none' || r.match_type === 'ambiguous' ? 'warning' : 'success'}>
                      {r.match_type}
                    </Badge>
                  </div>
                ))}
              </div>
            </Card>
          )}
        </div>
      )}

      <Modal open={priceModalOpen} onClose={() => setPriceModalOpen(false)} title="Configure Model Price (USD / 1M tokens)" maxWidth="max-w-md">
        <form onSubmit={handleSavePrice} className="space-y-4">
          <Field label="Model Name">
            <Input required value={modelName} onChange={(e) => setModelName(e.target.value)} placeholder="claude-sonnet-4" />
          </Field>
          <div className="grid grid-cols-2 gap-3">
            <Field label="Input ($ / 1M)">
              <Input type="number" step="0.0001" min={0} value={inputRate} onChange={(e) => setInputRate(e.target.value)} placeholder="3.00" />
            </Field>
            <Field label="Output ($ / 1M)">
              <Input type="number" step="0.0001" min={0} value={outputRate} onChange={(e) => setOutputRate(e.target.value)} placeholder="15.00" />
            </Field>
            <Field label="Cache Read ($ / 1M)">
              <Input type="number" step="0.0001" min={0} value={cacheReadRate} onChange={(e) => setCacheReadRate(e.target.value)} placeholder="0.30" />
            </Field>
            <Field label="Cache Write ($ / 1M)">
              <Input type="number" step="0.0001" min={0} value={cacheWriteRate} onChange={(e) => setCacheWriteRate(e.target.value)} placeholder="3.75" />
            </Field>
          </div>
          <div className="flex justify-end gap-2 pt-2">
            <Button type="button" variant="outline" onClick={() => setPriceModalOpen(false)}>
              Cancel
            </Button>
            <Button type="submit">Save Price</Button>
          </div>
        </form>
      </Modal>
    </div>
  );
}
