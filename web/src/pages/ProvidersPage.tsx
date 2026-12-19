import { useCallback, useEffect, useId, useRef, useState } from 'react';
import type { FormEvent } from 'react';
import { Button, Checkbox, Chip, Disclosure, Label } from '@heroui/react';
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
  ConsoleActionsMenu,
  ConsoleConfirmDialog,
  ConsoleDataRegion,
  ConsoleFeedback,
  ConsoleForm,
  ConsoleFormActions,
  ConsoleModal,
  ConsolePageHeader,
  ConsoleSelect,
  ConsoleTextarea,
  ConsoleTextField,
  type ConsoleAction,
  type ConsoleTableColumn,
} from '@/components/console-ui';

const ALL_FORMATS: WireFormat[] = [
  'anthropic',
  'openai-chat',
  'openai-responses',
  'openai-image-generation',
  'openai-image-edit',
];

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
  supports_streaming: boolean;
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
  add_to_default: boolean;
}

function emptyForm(): ProviderFormState {
  return {
    name: '',
    provider_type: 'relay',
    base_url: '',
    formats: [...ALL_FORMATS],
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
    supports_streaming: true,
    timeout_ms: '60000',
    stream_idle_timeout_ms: '90000',
    max_concurrency: '0',
    cb_failure_threshold: '0',
    cb_cooldown_s: '60',
    extra_headers_text: '',
    drop_codes: '',
    drop_message: '',
    enabled: true,
    keys: '',
    alias_prefix: '',
    add_to_default: true,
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
    supports_streaming: p.supports_streaming,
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
    add_to_default: true,
  };
}

function parseKeyValueLines(text: string, sep: '=' | ':'): Record<string, string> {
  const out: Record<string, string> = Object.create(null);
  for (const rawLine of text.split('\n')) {
    const line = rawLine.trim();
    if (!line || line.startsWith('#')) continue;
    const idx = line.indexOf(sep);
    if (idx > 0) {
      const k = line.slice(0, idx).trim();
      const v = line.slice(idx + 1).trim();
      if (k && (v || sep === ':')) out[k] = v;
    }
  }
  return out;
}

const PROVIDER_TYPES = [
  { value: 'relay', label: 'Third-party relay' },
  { value: 'openai', label: 'OpenAI compatible' },
  { value: 'anthropic', label: 'Anthropic compatible' },
  { value: 'openai-responses', label: 'OpenAI Responses' },
  { value: 'custom', label: 'Custom' },
];

const KEY_STRATEGIES = [
  { value: 'sequential', label: 'Sequential' },
  { value: 'round_robin', label: 'Round-robin' },
  { value: 'weighted', label: 'Weighted' },
];

const PROTOCOL_MODES = [
  { value: 'passthrough', label: 'Passthrough' },
  { value: 'translate', label: 'Translate between OpenAI and Anthropic' },
];

const BALANCE_MODES = [
  { value: 'standard', label: 'Standard OpenAI/new-api' },
  { value: 'custom', label: 'Custom JSON endpoint' },
  { value: 'none', label: 'None' },
];

const RECHECK_MODES = [
  { value: 'auto', label: 'Automatic (balance, then one-token test)' },
  { value: 'balance', label: 'Balance only' },
  { value: 'manual', label: 'Manual only' },
];

interface ConnectionResult {
  ok: boolean;
  count?: number;
  status?: number;
  message?: string;
  ms: number;
}

interface BalanceResult {
  key_id: number;
  supported: boolean;
  balance: number | null;
  error: string | null;
}

interface ProviderResults {
  models?: string[];
  balances?: BalanceResult[];
  error?: string;
}

type RowAction = 'models' | 'balances' | 'status' | 'delete';

function ProviderCheckbox({ label, value, onChange }: {
  label: string;
  value: boolean;
  onChange: (selected: boolean) => void;
}) {
  return (
    <Checkbox className="min-h-11" isSelected={value} onChange={onChange}>
      <Checkbox.Control><Checkbox.Indicator /></Checkbox.Control>
      <Checkbox.Content><Label>{label}</Label></Checkbox.Content>
    </Checkbox>
  );
}

export function ProvidersPage() {
  const [providers, setProviders] = useState<ProviderDTO[]>([]);
  const [listState, setListState] = useState<'loading' | 'ready' | 'stale' | 'error'>('loading');
  const [listError, setListError] = useState('');
  const [modalOpen, setModalOpen] = useState(false);
  const [editing, setEditing] = useState<ProviderDTO | null>(null);
  const [form, setForm] = useState<ProviderFormState>(emptyForm);
  const [saving, setSaving] = useState(false);
  const [formError, setFormError] = useState('');
  const [notice, setNotice] = useState('');
  const [deleteTarget, setDeleteTarget] = useState<ProviderDTO | null>(null);
  const [deleteError, setDeleteError] = useState('');
  const [connection, setConnection] = useState<ConnectionResult | 'pending' | { error: string } | null>(null);
  const [results, setResults] = useState<Record<number, ProviderResults>>({});
  const [pending, setPending] = useState<Record<number, RowAction>>({});
  const formId = useId();
  const listRequest = useRef<AbortController | null>(null);
  const connectionRequest = useRef<AbortController | null>(null);
  const rowRequests = useRef(new Map<number, AbortController>());
  const hasLoaded = useRef(false);
  const addButton = useRef<HTMLButtonElement>(null);
  const menuButtons = useRef(new Map<number, HTMLButtonElement>());
  const deleteOpener = useRef<HTMLButtonElement | null>(null);
  const lifetime = useRef(0);
  const saveOperation = useRef<symbol | null>(null);
  const opener = useRef<HTMLElement | null>(null);

  const load = useCallback(async () => {
    listRequest.current?.abort();
    const request = new AbortController();
    listRequest.current = request;
    setListState('loading');
    try {
      const result = await api.get<{ providers: ProviderDTO[] }>('/providers', { signal: request.signal });
      if (request.signal.aborted) return;
      hasLoaded.current = true;
      setProviders(result.providers);
      setListState('ready');
      return result.providers;
    } catch (error) {
      if (request.signal.aborted) return;
      setListError((error as Error).message);
      setListState(hasLoaded.current ? 'stale' : 'error');
    }
  }, []);

  useEffect(() => {
    void load();
    return () => {
      lifetime.current += 1;
      listRequest.current?.abort();
      connectionRequest.current?.abort();
      for (const request of rowRequests.current.values()) request.abort();
      rowRequests.current.clear();
    };
  }, [load]);

  const update = <K extends keyof ProviderFormState>(field: K, value: ProviderFormState[K]) => {
    if (field === 'base_url' || field === 'extra_headers_text' || field === 'keys') {
      connectionRequest.current?.abort();
      connectionRequest.current = null;
      setConnection(null);
    }
    setForm((current) => ({ ...current, [field]: value }));
  };

  const openForm = (provider: ProviderDTO | null, element: Element | null) => {
    if (saveOperation.current || (provider && rowRequests.current.has(provider.id))) return;
    opener.current = element instanceof HTMLElement ? element : null;
    setEditing(provider);
    setForm(provider ? formFromProvider(provider) : emptyForm());
    setConnection(null);
    setFormError('');
    setModalOpen(true);
  };

  const closeForm = () => {
    connectionRequest.current?.abort();
    connectionRequest.current = null;
    setModalOpen(false);
    setForm(emptyForm());
    requestAnimationFrame(() => {
      if (opener.current?.isConnected) opener.current.focus();
      else addButton.current?.focus();
    });
  };

  const toggleFormat = (format: WireFormat, selected: boolean) => {
    setForm((current) => {
      const formats = selected ? [...current.formats, format] : current.formats.filter((item) => item !== format);
      return formats.length ? { ...current, formats } : current;
    });
  };

  const testConnection = async () => {
    if (connectionRequest.current || saveOperation.current) return;
    const request = new AbortController();
    connectionRequest.current = request;
    setConnection('pending');
    try {
      const reply = await api.post<ConnectionResult>('/providers/test-connection', {
        base_url: form.base_url,
        extra_headers: parseKeyValueLines(form.extra_headers_text, ':'),
        keys: form.keys || undefined,
        provider_id: editing?.id,
      }, { signal: request.signal });
      if (!request.signal.aborted) setConnection(reply);
    } catch (error) {
      if (!request.signal.aborted) setConnection({ error: (error as Error).message });
    } finally {
      if (connectionRequest.current === request) connectionRequest.current = null;
    }
  };

  const handleSave = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (saveOperation.current || connectionRequest.current) return;
    const generation = lifetime.current;
    const operation = Symbol();
    saveOperation.current = operation;
    setSaving(true);
    setFormError('');
    try {
      const original = editing ? formFromProvider(editing) : null;
      const payload = {
        name: form.name,
        provider_type: form.provider_type,
        base_url: form.base_url,
        formats: form.formats,
        protocol_mode: form.protocol_mode,
        key_strategy: form.key_strategy,
        ...(form.model_map_text !== original?.model_map_text && { model_map: parseKeyValueLines(form.model_map_text, '=') }),
        model_allowlist: form.model_allowlist,
        balance_mode: form.balance_mode,
        balance_path: editing ? form.balance_path : form.balance_path || null,
        balance_field: editing ? form.balance_field : form.balance_field || null,
        balance_divisor: Number(form.balance_divisor) || 1,
        recheck_mode: form.recheck_mode,
        recheck_hours: Number(form.recheck_hours) || 6,
        test_model: editing ? form.test_model : form.test_model || null,
        parse_usage: form.parse_usage,
        supports_streaming: form.supports_streaming,
        timeout_ms: Number(form.timeout_ms) || 60000,
        stream_idle_timeout_ms: Number(form.stream_idle_timeout_ms) || 90000,
        max_concurrency: Number(form.max_concurrency) || 0,
        cb_failure_threshold: form.cb_failure_threshold.trim() === '' || !Number.isFinite(Number(form.cb_failure_threshold)) ? 0 : Number(form.cb_failure_threshold),
        cb_cooldown_s: Number(form.cb_cooldown_s) || 60,
        ...(form.extra_headers_text !== original?.extra_headers_text && { extra_headers: parseKeyValueLines(form.extra_headers_text, ':') }),
        drop_codes: form.drop_codes,
        drop_message: form.drop_message,
        enabled: form.enabled,
        ...(!editing && {
          keys: form.keys,
          alias_prefix: form.alias_prefix || undefined,
          add_to_default: form.add_to_default,
        }),
      };

      let modelsError = '';
      if (editing) {
        await api.put('/providers/' + editing.id, payload);
      } else {
        const result = await api.post<{ id: number; models_error: string | null }>('/providers', payload);
        modelsError = result.models_error ?? '';
        if (generation === lifetime.current && modelsError) {
          setResults((current) => ({ ...current, [result.id]: { error: 'Initial model discovery: ' + modelsError } }));
        }
      }
      if (generation !== lifetime.current || saveOperation.current !== operation) return;

      setNotice(editing ? 'Provider updated.' : 'Provider created.');
      closeForm();
      await load();
    } catch (error) {
      if (generation === lifetime.current && saveOperation.current === operation) {
        setFormError((error as Error).message);
      }
    } finally {
      if (generation === lifetime.current && saveOperation.current === operation) {
        saveOperation.current = null;
        setSaving(false);
      }
    }
  };

  const openDelete = (provider: ProviderDTO) => {
    if (rowRequests.current.has(provider.id)) return;
    deleteOpener.current = menuButtons.current.get(provider.id) ?? null;
    setDeleteError('');
    setDeleteTarget(provider);
  };

  const closeDelete = () => {
    setDeleteTarget(null);
    requestAnimationFrame(() => {
      if (deleteOpener.current?.isConnected) deleteOpener.current.focus();
      else addButton.current?.focus();
    });
  };

  const runRowAction = async (provider: ProviderDTO, action: RowAction) => {
    const id = provider.id;
    if (rowRequests.current.has(id)) return;
    const request = new AbortController();
    rowRequests.current.set(id, request);
    setPending((current) => ({ ...current, [id]: action }));
    setResults((current) => ({ ...current, [id]: { ...current[id], error: undefined } }));
    setNotice('');
    const path = '/providers/' + id;
    const diagnosticOptions = { signal: request.signal };

    try {
      if (action === 'models') {
        const { models } = await api.post<{ models: string[] }>(path + '/fetch-models', undefined, diagnosticOptions);
        if (!request.signal.aborted) setResults((current) => ({ ...current, [id]: { ...current[id], models } }));
      } else if (action === 'balances') {
        const { results: balances } = await api.post<{ results: BalanceResult[] }>(path + '/check-balances', undefined, diagnosticOptions);
        if (!request.signal.aborted) setResults((current) => ({ ...current, [id]: { ...current[id], balances } }));
      } else if (action === 'status') {
        await api.put(path, { enabled: !provider.enabled });
        if (!request.signal.aborted) {
          setProviders((current) => current.map((row) => row.id === id ? { ...row, enabled: !provider.enabled } : row));
          setNotice(provider.name + (provider.enabled ? ' disabled.' : ' enabled.'));
        }
      } else {
        await api.del(path);
        if (!request.signal.aborted) {
          setProviders((current) => current.filter((row) => row.id !== id));
          setNotice(provider.name + ' deleted.');
        }
      }
      if (!request.signal.aborted) await load();
    } catch (error) {
      if (request.signal.aborted) return;
      const message = (error as Error).message;
      if (action === 'delete') {
        setDeleteError(message);
        throw error;
      }
      const operationLabel = { models: 'Fetch models', balances: 'Check balances', status: 'Update status' }[action];
      setResults((current) => ({ ...current, [id]: { ...current[id], error: operationLabel + ': ' + message } }));
    } finally {
      if (rowRequests.current.get(id) === request) {
        rowRequests.current.delete(id);
        setPending((current) => {
          const next = { ...current };
          delete next[id];
          return next;
        });
      }
    }
  };

  const columns: ConsoleTableColumn<ProviderDTO>[] = [
    { key: 'provider', label: 'Provider', isRowHeader: true, render: (provider) => (
      <div className="w-48 space-y-1 wrap-anywhere">
        <p className="font-semibold">{provider.name}</p>
        <p className="text-sm text-muted">
          {PROVIDER_TYPES.find((type) => type.value === provider.provider_type)?.label ?? provider.provider_type}
        </p>
        <p className="font-mono text-sm text-muted">{provider.base_url}</p>
      </div>
    ) },
    { key: 'status', label: 'Status', render: (provider) => (
      <div className="space-y-2">
        <Chip color={provider.enabled ? 'success' : 'default'} variant="soft">
          {provider.enabled ? 'Enabled' : 'Disabled'}
        </Chip>
        {provider.cb_failure_threshold <= 0 ? (
          <p className="text-sm text-muted">Circuit breaker off</p>
        ) : provider.circuit ? (
          <p className="text-sm text-muted">Circuit {provider.circuit.state.replace('_', ' ')}</p>
        ) : <p className="text-sm text-muted">Circuit status unavailable</p>}
      </div>
    ) },
    { key: 'configuration', label: 'Configuration', render: (provider) => (
      <div className="w-52 space-y-1 text-sm">
        <p>{provider.key_strategy} · {provider.protocol_mode}</p>
        {provider.model_allowlist ? <p>Strict allowlist</p> : null}
        {!provider.supports_streaming ? <p>Non-streaming</p> : null}
        <p className="wrap-anywhere font-mono text-muted">{provider.formats.join(', ')}</p>
      </div>
    ) },
    { key: 'activity', label: 'Activity', render: (provider) => (
      <div className="w-36 text-sm tabular-nums">
        <p>{provider.keys.filter((key) => key.status === 'active').length} of {provider.keys.length} keys active</p>
        <p>{provider.models.length} models · {fmtMs(provider.timeout_ms)}</p>
        {provider.routes.length ? <p className="wrap-anywhere">Routes: {provider.routes.join(', ')}</p> : null}
      </div>
    ) },
    { key: 'actions', label: 'Actions', render: (provider) => {
      const operation = pending[provider.id];
      const outcome = results[provider.id];
      const actions: ConsoleAction[] = [
        ...(provider.balance_mode === 'none' ? [] : [{ id: 'balances', label: 'Check Balances' }]),
        { id: 'status', label: provider.enabled ? 'Disable' : 'Enable' },
        { id: 'edit', label: 'Edit' },
        { id: 'delete', label: 'Delete', variant: 'danger' },
      ];
      return (
        <div className="w-56 space-y-2">
          <div className="flex gap-2">
            <Button
              className="min-h-11"
              isDisabled={Boolean(operation) || !provider.keys.length}
              isPending={operation === 'models'}
              onPress={() => void runRowAction(provider, 'models')}
              variant="outline"
            >
              Models
            </Button>
            <ConsoleActionsMenu
              accessibleLabel={'More actions for ' + provider.name}
              actions={actions}
              isDisabled={Boolean(operation)}
              label="More"
              triggerRef={(element) => {
                if (element) menuButtons.current.set(provider.id, element);
                else menuButtons.current.delete(provider.id);
              }}
              onAction={(id) => {
                if (id === 'edit') openForm(provider, menuButtons.current.get(provider.id) ?? null);
                else if (id === 'delete') openDelete(provider);
                else if (id === 'balances' || id === 'status') void runRowAction(provider, id);
              }}
            />
          </div>
          {!provider.keys.length ? <p className="text-sm text-muted">Add an API key to fetch models.</p> : null}
          {provider.balance_mode === 'none' ? <p className="text-sm text-muted">Balance checks unsupported by configuration.</p> : null}
          <div aria-live="polite" className="space-y-2 text-sm wrap-anywhere">
            {operation === 'models' ? <p>Fetching models…</p> : null}
            {operation === 'balances' ? <p>Checking balances…</p> : null}
            {operation === 'status' ? <p>Updating status…</p> : null}
            {outcome?.error ? <p className="text-danger">{outcome.error}</p> : null}
            {outcome?.models ? (
              <div>
                <p>Fetched {outcome.models.length} models.</p>
                {outcome.models.length ? <ul className="font-mono text-muted">
                  {outcome.models.map((model, index) => <li key={index}>{model}</li>)}
                </ul> : null}
              </div>
            ) : null}
            {outcome?.balances ? (
              <div>
                <p>Checked {outcome.balances.length} key balances.</p>
                <ul>
                  {outcome.balances.map((result) => {
                    const key = provider.keys.find((entry) => entry.id === result.key_id);
                    const name = key?.alias || key?.key_hint || 'Key ' + result.key_id;
                    const value = result.error || (!result.supported ? 'Unsupported' : result.balance ?? 'No balance returned');
                    return <li key={result.key_id}>{name}: {value}</li>;
                  })}
                </ul>
              </div>
            ) : null}
          </div>
        </div>
      );
    } },
  ];

  return (
    <div className="space-y-4">
      <ConsolePageHeader
        title="Providers"
        description="Configure upstream connections, model mappings, and key selection."
        actions={
          <>
            <Button className="min-h-11" onPress={() => void load()} variant="outline">Refresh</Button>
            <Button className="min-h-11 [--button-fg:var(--eclipse)]" ref={addButton} onPress={(event) => openForm(null, event.target)}>Add Provider</Button>
          </>
        }
      />
      {notice ? <p className="wrap-anywhere text-sm" role="status">{notice}</p> : null}
      <ConsoleDataRegion
        label="Providers"
        state={listState}
        columns={columns}
        rows={providers}
        rowKey={(provider) => provider.id}
        emptyState={{
          kind: 'empty',
          title: 'No providers yet',
          description: 'Add an upstream provider to start routing traffic.',
          action: <Button onPress={(event) => openForm(null, event.target)} variant="outline">Add First Provider</Button>,
        }}
        statusMessage={listState === 'error'
          ? "Couldn't load providers. Check that the gateway is running, then retry. " + listError
          : listState === 'stale' ? 'Refresh failed. Showing the last successful results. ' + listError : undefined}
        onRetry={() => void load()}
      />
      <ConsoleModal
        open={modalOpen}
        onOpenChange={(open) => { if (!open && !saveOperation.current) closeForm(); }}
        dismissable={!saving}
        title={editing ? 'Edit provider' : 'Add Provider'}
        footer={<ConsoleFormActions form={formId} submitLabel={editing ? 'Save Changes' : 'Create Provider'}
          isPending={saving} isSubmitDisabled={connection === 'pending'} onCancel={closeForm} />}
      >
        <ConsoleForm id={formId} onSubmit={(event) => void handleSave(event)} isPending={saving} isSubmitDisabled={connection === 'pending'}>
          {formError ? <ConsoleFeedback state="error" title="Couldn't save provider. Your edits are still available." description={formError} /> : null}
          <ConsoleTextField label="Provider name" isRequired value={form.name} onChange={(value) => update('name', value)} />
          <ConsoleSelect
            label="Provider type"
            options={PROVIDER_TYPES.some((option) => option.value === form.provider_type)
              ? PROVIDER_TYPES : [...PROVIDER_TYPES, { value: form.provider_type, label: form.provider_type }]}
            value={form.provider_type}
            onChange={(value) => update('provider_type', value)}
          />
          <div className="flex flex-wrap items-end gap-2">
            <div className="min-w-40 flex-1">
              <ConsoleTextField
                label="Upstream base URL"
                isRequired
                type="url"
                value={form.base_url}
                onChange={(value) => update('base_url', value)}
              />
            </div>
            <Button
              className="min-h-11"
              isDisabled={!form.base_url.trim() || (!form.keys.trim() && !editing?.keys.length) || connection === 'pending'}
              isPending={connection === 'pending'}
              onPress={() => void testConnection()}
              type="button"
              variant="outline"
            >
              Test
            </Button>
          </div>
          <p className="text-sm text-muted">
            Use the upstream base URL, with or without a trailing /v1. A key is required to test.
          </p>
          {connection === 'pending' ? <ConsoleFeedback state="loading" title="Testing connection…" /> : null}
          {connection && connection !== 'pending' && (
            'error' in connection
              ? <ConsoleFeedback state="error" title="Connection request failed." description={connection.error} />
              : <p className="wrap-anywhere text-sm" role="status">
                  {connection.ok ? 'Connected. Found ' + (connection.count ?? 0) + ' models.'
                    : 'Connection failed' + (connection.status ? ' (HTTP ' + connection.status + ')' : '') + '. ' + (connection.message ?? '')}
                  {' '}{fmtMs(connection.ms)}
                </p>
          )}
          <fieldset className="space-y-2">
            <legend className="text-sm font-semibold">Wire formats</legend>
            <div className="flex flex-wrap gap-x-4 gap-y-2">
              {ALL_FORMATS.map((format) => (
                <Checkbox
                  className="min-h-11"
                  isDisabled={form.formats.length === 1 && form.formats.includes(format)}
                  isSelected={form.formats.includes(format)}
                  key={format}
                  onChange={(selected) => toggleFormat(format, selected)}
                >
                  <Checkbox.Control><Checkbox.Indicator /></Checkbox.Control>
                  <Checkbox.Content><Label className="font-mono">{format}</Label></Checkbox.Content>
                </Checkbox>
              ))}
            </div>
          </fieldset>
          <div className="grid gap-4 sm:grid-cols-2">
            <ConsoleSelect label="Key selection strategy" options={KEY_STRATEGIES} value={form.key_strategy} onChange={(value) => update('key_strategy', value as KeyStrategy)} />
            <ConsoleSelect label="Protocol mode" options={PROTOCOL_MODES} value={form.protocol_mode} onChange={(value) => update('protocol_mode', value as ProtocolMode)} />
          </div>
          <ConsoleTextarea label="Model mapping" description="Use client=upstream, one mapping per line. Supports * and ? globs." value={form.model_map_text} onChange={(value) => update('model_map_text', value)} />
          <ProviderCheckbox label="Strict model allowlist" value={form.model_allowlist} onChange={(value) => update('model_allowlist', value)} />
          <div className="space-y-1">
            <ProviderCheckbox label="Supports streaming" value={form.supports_streaming} onChange={(value) => update('supports_streaming', value)} />
            <p className="text-sm text-muted">
              Disable when this provider or its models do not support upstream SSE streaming. Streaming client requests will be sent upstream with stream=false and converted back to SSE.
            </p>
          </div>
          {!editing ? (
            <>
              <ConsoleTextarea label="Initial API keys" description="Separate keys with newlines or commas." value={form.keys} onChange={(value) => update('keys', value)} />
              <ConsoleTextField label="Alias prefix (optional)" value={form.alias_prefix} onChange={(value) => update('alias_prefix', value)} />
              <ProviderCheckbox label="Add to the default route" value={form.add_to_default} onChange={(value) => update('add_to_default', value)} />
            </>
          ) : null}
          <Disclosure className="border-t border-separator pt-2">
            <Disclosure.Heading>
              <Disclosure.Trigger className="min-h-11">Advanced options<Disclosure.Indicator /></Disclosure.Trigger>
            </Disclosure.Heading>
            <Disclosure.Content>
              <Disclosure.Body className="space-y-4 pb-2">
                <div className="grid gap-4 sm:grid-cols-2">
                  <ConsoleTextField label="Timeout (ms)" type="number" min={1000} max={300000} value={form.timeout_ms} onChange={(value) => update('timeout_ms', value)} />
                  <ConsoleTextField label="Stream idle timeout (ms)" type="number" min={5000} max={600000} value={form.stream_idle_timeout_ms} onChange={(value) => update('stream_idle_timeout_ms', value)} />
                  <ConsoleTextField label="Max concurrency" description="0 means uncapped." type="number" min={0} max={10000} value={form.max_concurrency} onChange={(value) => update('max_concurrency', value)} />
                  <ConsoleTextField label="Circuit failure threshold" description="0 disables circuit breaker isolation." type="number" min={0} max={100} value={form.cb_failure_threshold} onChange={(value) => update('cb_failure_threshold', value)} />
                  <ConsoleTextField label="Circuit cooldown (seconds)" type="number" min={5} max={3600} value={form.cb_cooldown_s} onChange={(value) => update('cb_cooldown_s', value)} />
                </div>
                <div className="grid gap-4 sm:grid-cols-2">
                  <ConsoleSelect label="Balance mode" options={BALANCE_MODES} value={form.balance_mode} onChange={(value) => update('balance_mode', value as BalanceMode)} />
                  <ConsoleSelect label="Recheck mode" options={RECHECK_MODES} value={form.recheck_mode} onChange={(value) => update('recheck_mode', value as RecheckMode)} />
                  <ConsoleTextField label="Recheck interval (hours)" type="number" min={0.25} max={720} step="any" value={form.recheck_hours} onChange={(value) => update('recheck_hours', value)} />
                  <ConsoleTextField label="Test model" value={form.test_model} onChange={(value) => update('test_model', value)} />
                  {form.balance_mode === 'custom' ? (
                    <>
                      <ConsoleTextField label="Balance path" value={form.balance_path} onChange={(value) => update('balance_path', value)} />
                      <ConsoleTextField label="Balance JSON field path" value={form.balance_field} onChange={(value) => update('balance_field', value)} />
                      <ConsoleTextField label="Balance divisor" type="number" min={1e-9} max={1e12} step="any" value={form.balance_divisor} onChange={(value) => update('balance_divisor', value)} />
                    </>
                  ) : null}
                </div>
                <ConsoleTextarea label="Custom HTTP headers" description="Use Name: Value, one header per line." value={form.extra_headers_text} onChange={(value) => update('extra_headers_text', value)} />
                <div className="grid gap-4 sm:grid-cols-2">
                  <ConsoleTextField label="Auto-drop HTTP status codes" description="For example, 401,403." value={form.drop_codes} onChange={(value) => update('drop_codes', value)} />
                  <ConsoleTextField label="Auto-drop body substring (optional)" value={form.drop_message} onChange={(value) => update('drop_message', value)} />
                </div>
                <div className="flex flex-wrap gap-4">
                  <ProviderCheckbox label="Parse token usage" value={form.parse_usage} onChange={(value) => update('parse_usage', value)} />
                  <ProviderCheckbox label="Enabled" value={form.enabled} onChange={(value) => update('enabled', value)} />
                </div>
              </Disclosure.Body>
            </Disclosure.Content>
          </Disclosure>
        </ConsoleForm>
      </ConsoleModal>
      <ConsoleConfirmDialog
        open={Boolean(deleteTarget)}
        onOpenChange={(open) => { if (!open) closeDelete(); }}
        title="Delete provider?"
        description={'Delete provider "' + (deleteTarget?.name ?? '') + '" and all its API keys? This cannot be undone.'}
        target=""
        effect=""
        confirmLabel="Delete provider"
        cancelLabel="Keep provider"
        errorMessage={deleteError}
        onConfirm={async () => { if (deleteTarget) await runRowAction(deleteTarget, 'delete'); }}
      />
    </div>
  );
}
