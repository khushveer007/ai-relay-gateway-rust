import { Button, Tabs } from '@heroui/react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { CloudDownload, Coins, Plus, RefreshCw } from 'lucide-react';
import {
  api,
  type ModelPriceResolutionDTO,
  type PriceDTO,
  type ProviderDTO,
} from '@/lib/api';
import { fmtRelative } from '@/lib/format';
import {
  Badge,
  Button as LegacyButton,
  Card,
  Field,
  Input,
  Modal,
  Select,
  useToast,
} from '@/components/ui';

import { ConsoleDataRegion, ConsoleFeedback, ConsolePageHeader, ConsoleTextField, type ConsoleTableColumn } from '@/components/console-ui';

interface ModelPriceResolutionPageDTO {
  models: ModelPriceResolutionDTO[];
  next_after: string | null;
}

type CatalogRead<T> = { data: T | null; loading: boolean; error: string | null };

function useCatalogRead<T>(fetchData: (signal: AbortSignal) => Promise<T>) {
  const [result, setResult] = useState<CatalogRead<T>>({ data: null, loading: true, error: null });
  const active = useRef<AbortController | null>(null);

  const reload = useCallback(async () => {
    active.current?.abort();
    const controller = new AbortController();
    active.current = controller;
    setResult((previous) => ({ ...previous, loading: true, error: null }));
    try {
      const data = await fetchData(controller.signal);
      if (!controller.signal.aborted) setResult({ data, loading: false, error: null });
      return data;
    } catch (error) {
      if (!controller.signal.aborted) {
        setResult((previous) => ({ ...previous, loading: false, error: (error as Error).message }));
      }
      return null;
    }
  }, [fetchData]);

  useEffect(() => {
    void reload();
    return () => active.current?.abort();
  }, [reload]);

  return { ...result, reload };
}

async function fetchModels(signal: AbortSignal) {
  const models: ModelPriceResolutionDTO[] = [];
  const seen = new Set<string>();
  let after: string | null = null;
  do {
    const path = after === null ? '/prices/models' : '/prices/models?' + new URLSearchParams({ after });
    const page: ModelPriceResolutionPageDTO = await api.get(path, { signal });
    models.push(...page.models);
    after = page.next_after;
    if (after !== null) {
      if (seen.has(after)) throw new Error('The gateway returned a repeated model cursor.');
      seen.add(after);
    }
  } while (after !== null);
  return models;
}

async function fetchProviders(signal: AbortSignal) {
  const result = await api.get<{ providers: ProviderDTO[] }>('/providers', { signal });
  return result.providers;
}

function tableState(result: CatalogRead<unknown>) {
  if (result.loading) return 'loading';
  if (result.error) return 'error';
  return 'ready';
}

interface CatalogModel {
  id: string;
  providers: Array<{ id: number; name: string }>;
  mappings: Array<{ providerId: number; pattern: string; provider: string }>;
}

const technicalText = 'block min-w-32 max-w-64 whitespace-normal break-all font-mono text-xs';

const modelColumns: ConsoleTableColumn<CatalogModel>[] = [
  { key: 'model', label: 'Model ID', isRowHeader: true, render: (model) => <code className={technicalText}>{model.id}</code> },
  {
    key: 'providers',
    label: 'Available providers',
    render: (model) => model.providers.length ? (
      <ul className="min-w-32 max-w-56 space-y-1">
        {model.providers.map((provider) => <li className="wrap-anywhere" key={provider.id}>{provider.name}</li>)}
      </ul>
    ) : <span className="text-foreground/80">None advertised</span>,
  },
  {
    key: 'mappings',
    label: 'Active mappings',
    render: (model) => model.mappings.length ? (
      <ul className="min-w-40 max-w-64 space-y-1">
        {model.mappings.map((mapping) => (
          <li className="wrap-anywhere" key={JSON.stringify([mapping.providerId, mapping.pattern])}>
            <span>{mapping.provider}</span>{' · '}<code className="font-mono text-xs">{mapping.pattern}</code>
          </li>
        ))}
      </ul>
    ) : <span className="text-foreground/80">None</span>,
  },
];

function collectModels(providers: ProviderDTO[], resolutions: ModelPriceResolutionDTO[]) {
  const models = new Map<string, CatalogModel>();
  const getModel = (id: string) => {
    const model = models.get(id) ?? { id, providers: [], mappings: [] };
    models.set(id, model);
    return model;
  };

  for (const resolution of resolutions) getModel(resolution.upstream_model);
  for (const provider of providers) {
    if (!provider.enabled) continue;
    for (const id of new Set(provider.models)) {
      getModel(id).providers.push({ id: provider.id, name: provider.name });
    }
    for (const [pattern, id] of Object.entries(provider.model_map)) {
      getModel(id).mappings.push({ providerId: provider.id, pattern, provider: provider.name });
    }
  }
  return [...models.values()].sort((a, b) => a.id.localeCompare(b.id));
}

export function ModelsPricingPage() {
  const modelsRead = useCatalogRead(fetchModels);
  const providersRead = useCatalogRead(fetchProviders);
  const [search, setSearch] = useState('');
  const models = collectModels(providersRead.data ?? [], modelsRead.data ?? []);
  const query = search.trim();
  const visible = models.some((model) => model.id === query)
    ? models.filter((model) => model.id === query)
    : models.filter((model) => model.id.toLowerCase().includes(query.toLowerCase()));

  return (
    <div className="min-w-0">
      <ConsolePageHeader title="Models & Pricing" description="Inspect discovered models, provider mappings and token prices." />
      <Tabs defaultSelectedKey="models" className="min-w-0">
        <Tabs.ListContainer>
          <Tabs.List aria-label="Models & Pricing">
            <Tabs.Tab id="models">Models<Tabs.Indicator /></Tabs.Tab>
            <Tabs.Tab id="pricing">Pricing<Tabs.Indicator /></Tabs.Tab>
          </Tabs.List>
        </Tabs.ListContainer>
        <Tabs.Panel id="models" className="min-w-0 space-y-4 pt-4">
          <div className="flex flex-wrap items-end gap-3">
            <div className="w-full max-w-sm">
              <ConsoleTextField label="Search models" value={search} onChange={setSearch} type="search" />
            </div>
            <Button type="button" variant="outline" onPress={() => { void modelsRead.reload(); void providersRead.reload(); }}
              isDisabled={modelsRead.loading || providersRead.loading}>
              Refresh models
            </Button>
          </div>
          {providersRead.error ? (
            <ConsoleFeedback state={providersRead.data ? 'stale' : 'partial'} title="Couldn't refresh provider availability and mappings."
              description={providersRead.error} onRetry={() => void providersRead.reload()} retryLabel="Retry providers" />
          ) : null}
          <ConsoleDataRegion label="Models" state={tableState(modelsRead)} statusMessage={modelsRead.error ?? undefined}
            onRetry={modelsRead.error ? () => void modelsRead.reload() : undefined} rows={visible} columns={modelColumns}
            rowKey={(model) => model.id} emptyState={query ? { kind: 'filtered-empty', title: 'No models match your search.' } : {
              kind: 'empty', title: 'No models discovered yet.',
              description: 'Fetch a catalog from the Providers page.',
            }} />
        </Tabs.Panel>
        <Tabs.Panel id="pricing" className="min-w-0 pt-4"><LegacyPricing resolutions={modelsRead.data ?? []} /></Tabs.Panel>
      </Tabs>
    </div>
  );
}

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

function LegacyPricing({ resolutions }: { resolutions: ModelPriceResolutionDTO[] }) {
  const { toast } = useToast();
  const [prices, setPrices] = useState<PriceDTO[]>([]);
  const [syncedAt, setSyncedAt] = useState<number | null>(null);
  const [syncSource, setSyncSource] = useState<'litellm' | 'openrouter'>('litellm');
  const [includePopular, setIncludePopular] = useState(true);
  const [syncing, setSyncing] = useState(false);
  const [priceModalOpen, setPriceModalOpen] = useState(false);
  const [modelName, setModelName] = useState('');
  const [inputRate, setInputRate] = useState('');
  const [outputRate, setOutputRate] = useState('');
  const [cacheReadRate, setCacheReadRate] = useState('');
  const [cacheWriteRate, setCacheWriteRate] = useState('');

  const load = async () => {
    try {
      const response = await api.get<{ prices: PriceDTO[]; synced_at: number | null; sync_source: string | null }>('/prices');
      setPrices(response.prices);
      setSyncedAt(response.synced_at);
      if (response.sync_source === 'openrouter' || response.sync_source === 'litellm') setSyncSource(response.sync_source);
    } catch (error) {
      toast((error as Error).message, 'error');
    }
  };

  useEffect(() => { void load(); }, []);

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
    <div className="legacy-view min-w-0 space-y-4">
      <div className="flex flex-wrap justify-end gap-2">
        <LegacyButton variant="outline" onClick={() => void load()} aria-label="Refresh prices"><RefreshCw className="h-4 w-4" /></LegacyButton>
        <LegacyButton onClick={() => {
          setModelName('');
          setInputRate('');
          setOutputRate('');
          setCacheReadRate('');
          setCacheWriteRate('');
          setPriceModalOpen(true);
        }}><Plus className="h-4 w-4" />Add Model Price</LegacyButton>
      </div>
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
                <LegacyButton onClick={() => void handleAutoSync()} disabled={syncing}>
                  <CloudDownload className={`h-4 w-4 ${syncing ? 'animate-pulse' : ''}`} />
                  {syncing ? 'Syncing…' : 'Sync Prices Now'}
                </LegacyButton>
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
                          <LegacyButton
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
                          </LegacyButton>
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
            <LegacyButton type="button" variant="outline" onClick={() => setPriceModalOpen(false)}>
              Cancel
            </LegacyButton>
            <LegacyButton type="submit">Save Price</LegacyButton>
          </div>
        </form>
      </Modal>
    </div>
  );
}
