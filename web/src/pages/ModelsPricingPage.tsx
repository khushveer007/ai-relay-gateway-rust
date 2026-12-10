import { Button, Checkbox, FieldError, Form, Input, Label, Tabs, TextField } from '@heroui/react';
import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from 'react';
import { api, type ModelPriceResolutionDTO, type PriceDTO, type ProviderDTO, type RateFields } from '@/lib/api';
import {
  ConsoleDataRegion, ConsoleFeedback, ConsoleModal, ConsolePageHeader, ConsoleSelect,
  ConsoleTextField, type ConsoleTableColumn,
} from '@/components/console-ui';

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
      if (controller.signal.aborted) return null;
      setResult({ data, loading: false, error: null });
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
  resolution: ModelPriceResolutionDTO | null;
  providers: Array<{ id: number; name: string }>;
  mappings: Array<{ providerId: number; pattern: string; provider: string }>;
}

const technicalText = 'block min-w-32 max-w-64 whitespace-normal break-all font-mono text-xs';

const matchLabels: Record<ModelPriceResolutionDTO['match_type'], string> = {
  pinned: 'Pinned',
  exact: 'Exact',
  normalized: 'Normalized',
  ambiguous: 'Ambiguous',
  none: 'No match',
};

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
  {
    key: 'resolution',
    label: 'Observed price resolution',
    render: ({ resolution }) => resolution ? (
      <div className="min-w-40 max-w-64 space-y-1">
        <p className="font-medium">{matchLabels[resolution.match_type]}</p>
        {resolution.priced_model ? <code className={technicalText}>{resolution.priced_model}</code> : null}
        {resolution.candidates.length ? (
          <div className="space-y-1">
            <p className="text-xs text-foreground/80">Candidates</p>
            <ul className="space-y-1">
              {resolution.candidates.map((candidate) => <li key={candidate}><code className={technicalText}>{candidate}</code></li>)}
            </ul>
          </div>
        ) : null}
      </div>
    ) : <span className="text-foreground/80">Resolution unavailable</span>,
  },
];

function collectModels(providers: ProviderDTO[], resolutions: ModelPriceResolutionDTO[]) {
  const models = new Map<string, CatalogModel>();
  const getModel = (id: string) => {
    const model = models.get(id) ?? { id, resolution: null, providers: [], mappings: [] };
    models.set(id, model);
    return model;
  };

  for (const resolution of resolutions) getModel(resolution.upstream_model).resolution = resolution;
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
  const models = useMemo(() => collectModels(providersRead.data ?? [], modelsRead.data ?? []),
    [providersRead.data, modelsRead.data]);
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
            <Tabs.Tab className="text-foreground data-[selected=true]:text-foreground" id="models">Models<Tabs.Indicator /></Tabs.Tab>
            <Tabs.Tab className="text-foreground data-[selected=true]:text-foreground" id="pricing">Pricing<Tabs.Indicator /></Tabs.Tab>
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
        <Tabs.Panel id="pricing" shouldForceMount className="min-w-0 pt-4 data-[inert]:hidden">
          <PricingPanel reloadModels={modelsRead.reload} />
        </Tabs.Panel>
      </Tabs>
    </div>
  );
}

interface PricePageDTO {
  prices: PriceDTO[];
  next_after: string | null;
  version: number;
  synced_at: number | null;
  sync_source: string | null;
}

type SyncSource = 'litellm' | 'openrouter';

interface SyncReport {
  source: SyncSource;
  synced: number;
  observed_models: number;
  total_catalog_entries: number;
  synced_at: number;
}

const syncOptions = [
  { value: 'litellm', label: 'LiteLLM' },
  { value: 'openrouter', label: 'OpenRouter' },
] as const;

const rateFields = [
  { key: 'input', label: 'Input' },
  { key: 'output', label: 'Output' },
  { key: 'cache_read', label: 'Cache read' },
  { key: 'cache_write', label: 'Cache write' },
] as const;

const emptyRates: RateFields = { input: null, output: null, cache_read: null, cache_write: null };
const maximumPrice = 1000;

interface PriceDraft {
  model: string;
  original: PriceDTO | null;
  fields: Record<keyof RateFields, string>;
}

async function fetchPrices(signal: AbortSignal) {
  const first = await api.get<PricePageDTO>('/prices', { signal });
  const prices = [...first.prices];
  const seen = new Set<string>();
  let after = first.next_after;
  while (after !== null) {
    if (seen.has(after)) throw new Error('The gateway returned a repeated price cursor.');
    seen.add(after);
    const page: PricePageDTO = await api.get('/prices?' + new URLSearchParams({ after }), { signal });
    prices.push(...page.prices);
    after = page.next_after;
  }
  return { ...first, next_after: null, prices };
}

function formatRate(pico: number | null) {
  return pico === null ? '—' : '$' + (pico / 1_000_000).toLocaleString('en-US', { maximumFractionDigits: 6 });
}

function RateList({ rates }: { rates: RateFields }) {
  return (
    <dl className="grid min-w-36 grid-cols-[1fr_auto] gap-x-3 gap-y-1 text-xs">
      {rateFields.map(({ key, label }) => (
        <div className="contents" key={key}>
          <dt className="text-foreground/80">{label}</dt>
          <dd className="text-right font-mono tabular-nums">{formatRate(rates[key])}</dd>
        </div>
      ))}
    </dl>
  );
}

function LongContextPrices({ price }: { price: PriceDTO }) {
  const tier = price.effective_tier;
  const hasOverride = Object.values(price.override_tier).some((rate) => rate !== null);
  if (tier.state === 'base' && !hasOverride) return <span className="whitespace-nowrap">Base rates apply</span>;
  if (tier.state === 'unsupported' && !hasOverride) return <span>Unsupported</span>;

  return (
    <details className="min-w-48 space-y-2">
      <summary className="cursor-pointer rounded-sm focus-visible:outline-2 focus-visible:outline-accent">
        {tier.state === 'supported' ? (
          tier.threshold_tokens === null ? 'Supported' : 'Above ' + tier.threshold_tokens.toLocaleString() + ' tokens'
        ) : tier.state === 'unsupported' ? 'Unsupported' : 'Base rates apply'}
      </summary>
      <div className="space-y-3">
        <div><p className="mb-1 font-medium">Catalog</p><RateList rates={price.catalog_tier.rates} /></div>
        <div><p className="mb-1 font-medium">Saved override</p><RateList rates={price.override_tier} /></div>
        <div><p className="mb-1 font-medium">Effective</p><RateList rates={price.effective_tier.rates} /></div>
      </div>
    </details>
  );
}

function makePriceDraft(original: PriceDTO | null): PriceDraft {
  const initial = original?.override_base ?? emptyRates;
  const asInput = (rate: number | null) => rate === null ? '' : String(rate / 1_000_000);
  return {
    model: original?.model ?? '',
    original,
    fields: {
      input: asInput(initial.input),
      output: asInput(initial.output),
      cache_read: asInput(initial.cache_read),
      cache_write: asInput(initial.cache_write),
    },
  };
}

function PricingPanel({ reloadModels }: { reloadModels: () => Promise<unknown> }) {
  const priceRead = useCatalogRead(fetchPrices);
  const [chosenSource, setChosenSource] = useState<SyncSource | null>(null);
  const [includePopular, setIncludePopular] = useState(true);
  const [syncReport, setSyncReport] = useState<SyncReport | null>(null);
  const [syncError, setSyncError] = useState('');
  const [saveReport, setSaveReport] = useState('');
  const [saveError, setSaveError] = useState('');
  const [draft, setDraft] = useState<PriceDraft | null>(null);
  const [modelError, setModelError] = useState('');
  const [rateErrors, setRateErrors] = useState<Partial<Record<keyof RateFields, string>>>({});
  const [pending, setPending] = useState<'sync' | 'save' | null>(null);
  const active = useRef(false);
  const mounted = useRef(true);
  const opener = useRef<HTMLElement | null>(null);
  const addButton = useRef<HTMLButtonElement>(null);
  const form = useRef<HTMLFormElement>(null);
  const focusAfterClose = useRef(false);
  const prices = priceRead.data?.prices ?? [];
  const source = chosenSource ?? (priceRead.data?.sync_source === 'openrouter' ? 'openrouter' : 'litellm');
  const canEdit = priceRead.data !== null && !priceRead.loading && !priceRead.error;

  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  useEffect(() => {
    if (!draft && !pending && focusAfterClose.current) {
      focusAfterClose.current = false;
      (opener.current?.isConnected ? opener.current : addButton.current)?.focus();
    }
    if (draft && !pending && saveError) form.current?.querySelector<HTMLInputElement>('input:not([readonly])')?.focus();
  }, [draft, pending, saveError]);

  function openPrice(price: PriceDTO | null, trigger: Element) {
    if (active.current || !canEdit) return;
    opener.current = trigger instanceof HTMLElement ? trigger : null;
    setSaveError('');
    setModelError('');
    setRateErrors({});
    setDraft(makePriceDraft(price));
  }

  function closePrice() {
    focusAfterClose.current = true;
    setDraft(null);
  }

  async function syncPrices() {
    if (active.current) return;
    active.current = true;
    setPending('sync');
    setSyncReport(null);
    setSyncError('');
    try {
      const result = await api.post<SyncReport>('/prices/sync', { source, include_popular: includePopular });
      if (!mounted.current) return;
      setSyncReport(result);
      await Promise.all([priceRead.reload(), reloadModels()]);
    } catch (error) {
      if (mounted.current) setSyncError((error as Error).message);
    } finally {
      active.current = false;
      if (mounted.current) setPending(null);
    }
  }

  async function savePrice(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!draft || active.current) return;

    const model = draft.model.trim();
    const modelInput = event.currentTarget.elements.namedItem('model') as HTMLInputElement | null;
    if (!model || new TextEncoder().encode(model).length > 512) {
      setModelError('Enter a model ID of up to 512 UTF-8 bytes.');
      modelInput?.focus();
      return;
    }
    if (!draft.original && prices.some((price) => price.model === model)) {
      setModelError('This model already has a price. Open its Edit price action.');
      modelInput?.focus();
      return;
    }

    const base = { ...emptyRates };
    const errors: Partial<Record<keyof RateFields, string>> = {};
    for (const { key } of rateFields) {
      const input = draft.fields[key].trim();
      const field = event.currentTarget.elements.namedItem(key) as HTMLInputElement | null;
      if (field?.validity.badInput) {
        errors[key] = 'Enter a numeric rate.';
        continue;
      }
      if (!input) continue;
      const usd = Number(input);
      const pico = Math.round(usd * 1_000_000);
      if (!Number.isFinite(usd) || usd < 0 || usd > maximumPrice) {
        errors[key] = 'Enter a rate from 0 to ' + maximumPrice.toLocaleString() + '.';
      } else if (Math.abs(usd * 10_000 - Math.round(usd * 10_000)) > 1e-8 && pico !== draft.original?.override_base[key]) {
        errors[key] = 'Enter a rate in increments of 0.0001.';
      } else {
        base[key] = pico;
      }
    }
    setRateErrors(errors);
    const invalidKey = Object.keys(errors)[0];
    if (invalidKey) {
      (event.currentTarget.elements.namedItem(invalidKey) as HTMLInputElement | null)?.focus();
      return;
    }

    active.current = true;
    setPending('save');
    setSaveError('');
    setSaveReport('');
    try {
      await api.put('/prices/override', { model, base, tier: draft.original?.override_tier ?? emptyRates });
      if (!mounted.current) return;
      closePrice();
      const [readback] = await Promise.all([priceRead.reload(), reloadModels()]);
      if (!mounted.current) return;
      const saved = readback?.prices.find((price) => price.model === model);
      setSaveReport(saved ? 'Saved price override for ' + saved.model + '.' : 'Price override accepted for ' + model + '. Refresh prices to verify the saved values.');
    } catch (error) {
      if (mounted.current) setSaveError((error as Error).message);
    } finally {
      active.current = false;
      if (mounted.current) setPending(null);
    }
  }

  const columns: ConsoleTableColumn<PriceDTO>[] = [
    { key: 'model', label: 'Model', isRowHeader: true, render: (price) => (
      <div className="space-y-1">
        <code className={technicalText}>{price.model}</code>
        <span className="block text-xs text-foreground/80">{price.catalog_imported ? 'Imported catalog' : 'No imported catalog'}</span>
      </div>
    ) },
    { key: 'catalog', label: 'Catalog base', render: (price) => <RateList rates={price.catalog_base} /> },
    { key: 'override', label: 'Saved base override', render: (price) => <RateList rates={price.override_base} /> },
    { key: 'effective', label: 'Effective base', render: (price) => <RateList rates={price.effective_base} /> },
    { key: 'tier', label: 'Long-context tier', render: (price) => <LongContextPrices price={price} /> },
    { key: 'actions', label: 'Actions', render: (price) => (
      <Button type="button" variant="outline" size="sm" className="min-h-10 whitespace-nowrap" aria-label={'Edit price for ' + price.model}
        isDisabled={pending !== null || !canEdit} onPress={(event) => openPrice(price, event.target)}>Edit price</Button>
    ) },
  ];

  const syncLabel = syncOptions.find((option) => option.value === syncReport?.source)?.label;
  const lastSource = syncOptions.find((option) => option.value === priceRead.data?.sync_source)?.label ?? priceRead.data?.sync_source;

  return (
    <div className="min-w-0 space-y-6">
      <section aria-labelledby="price-sync-heading" className="min-w-0 space-y-3">
        <h2 id="price-sync-heading" className="text-base font-semibold">Catalog sync</h2>
        {priceRead.data?.synced_at != null ? (
          <p className="text-sm text-foreground/80">Last synced {new Date(priceRead.data.synced_at).toLocaleString()}{lastSource ? ' from ' + lastSource : ''}.</p>
        ) : <p className="text-sm text-foreground/80">No catalog sync recorded.</p>}
        <div className="flex flex-wrap items-end gap-3">
          <div className="w-full max-w-60">
            <ConsoleSelect label="Catalog source" value={source} options={syncOptions}
              onChange={(value) => setChosenSource(value as SyncSource)} isDisabled={pending !== null} />
          </div>
          <Checkbox className="min-h-11" isSelected={includePopular} onChange={setIncludePopular} isDisabled={pending !== null}>
            <Checkbox.Content><Checkbox.Control><Checkbox.Indicator /></Checkbox.Control>Include flagship models</Checkbox.Content>
          </Checkbox>
          <Button type="button" className="min-h-11 [--button-fg:var(--eclipse)]" isPending={pending === 'sync'}
            isDisabled={pending !== null} onPress={() => void syncPrices()}>
            {pending === 'sync' ? 'Syncing…' : 'Sync Prices Now'}
          </Button>
        </div>
        {syncError ? <ConsoleFeedback state="error" title="Couldn't sync prices." description={syncError} /> : null}
        {syncReport ? <p role="status" className="text-sm text-foreground">
          Synced {syncReport.synced.toLocaleString()} prices from {syncLabel ?? syncReport.source}.
          {' '}{syncReport.observed_models.toLocaleString()} observed models and {syncReport.total_catalog_entries.toLocaleString()} catalog entries scanned.
        </p> : null}
      </section>
      <section aria-label="Pricing catalog" className="min-w-0 space-y-3">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h2 className="text-base font-semibold">Model prices</h2>
            <p className="text-sm text-foreground/80">Rates in USD per 1 million tokens. A dash indicates an unset rate.</p>
          </div>
          <div className="flex flex-wrap gap-2">
            <Button type="button" variant="outline" onPress={() => void priceRead.reload()}
              isDisabled={pending !== null || priceRead.loading}>Refresh prices</Button>
            <Button ref={addButton} type="button" variant="secondary" isDisabled={pending !== null || !canEdit}
              onPress={(event) => openPrice(null, event.target)}>Add Model Price</Button>
          </div>
        </div>
        {saveReport ? <p role="status" className="wrap-anywhere text-sm">{saveReport}</p> : null}
        <ConsoleDataRegion label="Model prices" state={tableState(priceRead)} rows={prices} columns={columns} rowKey={(price) => price.model}
          statusMessage={priceRead.error ?? undefined} onRetry={priceRead.error ? () => void priceRead.reload() : undefined}
          emptyState={{ kind: 'empty', title: 'No model prices configured yet', description: 'Add model prices to enable automatic cost tracking.' }} />
      </section>

      <ConsoleModal open={!!draft} onOpenChange={(open) => { if (!open && !active.current) closePrice(); }}
        title={draft?.original ? 'Edit price override' : 'Add model price'} dismissable={pending !== 'save'}
        footer={(
          <>
            <Button type="button" variant="tertiary" isDisabled={pending === 'save'} onPress={closePrice}>Cancel</Button>
            <Button type="submit" form="price-override" className="[--button-fg:var(--eclipse)]"
              isDisabled={pending !== null} isPending={pending === 'save'}>{pending === 'save' ? 'Saving…' : 'Save Price'}</Button>
          </>
        )}>
        {draft ? (
          <Form ref={form} id="price-override" validationBehavior="aria" onSubmit={savePrice} className="min-w-0 space-y-4">
            {saveError ? <ConsoleFeedback state="error" title="Couldn't save price. Your edits are still available." description={saveError} /> : null}
            <TextField name="model" isRequired isReadOnly={draft.original !== null} isDisabled={pending === 'save'}
              isInvalid={!!modelError} value={draft.model} onChange={(model) => { setDraft({ ...draft, model }); setModelError(''); }}>
              <Label>Model ID</Label><Input className="w-full font-mono" />
              {modelError ? <FieldError>{modelError}</FieldError> : null}
            </TextField>
            <p className="text-sm text-foreground/80">USD per 1 million tokens. Leave a rate blank to inherit the catalog rate. Enter 0 to override it with zero.</p>
            <div className="grid gap-3 sm:grid-cols-2">
              {rateFields.map(({ key, label }) => (
                <TextField key={key} type="number" name={key} isDisabled={pending === 'save'} isInvalid={!!rateErrors[key]}
                  value={draft.fields[key]} onChange={(value) => {
                    setDraft({ ...draft, fields: { ...draft.fields, [key]: value } });
                    setRateErrors((previous) => ({ ...previous, [key]: undefined }));
                  }}>
                  <Label>{label + ' (USD per 1M)'}</Label>
                  <Input className="w-full" min={0} max={maximumPrice} step={0.0001} />
                  {rateErrors[key] ? <FieldError>{rateErrors[key]}</FieldError> : null}
                </TextField>
              ))}
            </div>
          </Form>
        ) : null}
      </ConsoleModal>
    </div>
  );
}
