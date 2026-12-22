import { useCollection, useOperation, useOperations } from '@/lib/config-requests';
import { useMenuButtons, useEditor, useRemoval } from '@/lib/config-dialogs';
import { useEffect, useRef, useState } from 'react';
import type { FormEvent } from 'react';
import { Button, Checkbox, Chip, Disclosure, Label } from '@heroui/react';
import { api, type BalanceMode, type KeyStrategy, type ProtocolMode, type ProviderDTO, type RecheckMode, type WireFormat } from '@/lib/api';
import { fmtMs } from '@/lib/format';
import {
  ConsoleActionsMenu, ConsoleConfirmDialog, ConsoleDataRegion, ConsoleFeedback, ConsoleForm, ConsoleFormActions, ConsoleModal, ConsolePageHeader, ConsoleSelect,
  ConsoleTextarea, ConsoleTextField, type ConsoleAction, type ConsoleTableColumn,
} from '@/components/console-ui';
const ALL_FORMATS: WireFormat[] = [ 'anthropic', 'openai-chat', 'openai-responses', 'openai-image-generation', 'openai-image-edit' ];
const emptyForm = {
  name: '', provider_type: 'relay', base_url: '', formats: ALL_FORMATS, protocol_mode: 'passthrough' as ProtocolMode, key_strategy: 'sequential' as KeyStrategy,
  model_map_text: '', model_allowlist: false, balance_mode: 'standard' as BalanceMode, balance_path: '', balance_field: '', balance_divisor: '1',
  recheck_mode: 'auto' as RecheckMode, recheck_hours: '6', test_model: '', parse_usage: true, supports_streaming: true, timeout_ms: '60000', stream_idle_timeout_ms: '90000',
  max_concurrency: '0', cb_failure_threshold: '0', cb_cooldown_s: '60', extra_headers_text: '', drop_codes: '', drop_message: '', enabled: true,
  keys: '', alias_prefix: '', add_to_default: true,
};
type ProviderFormState = typeof emptyForm;
function formFromProvider(p: ProviderDTO): ProviderFormState {
  const lines = (values: Record<string, string>, separator: string) => Object.entries(values).map(([key, value]) => key + separator + value).join('\n');
  return {...emptyForm, name: p.name, provider_type: p.provider_type, base_url: p.base_url, formats: p.formats, protocol_mode: p.protocol_mode,
    key_strategy: p.key_strategy, model_map_text: lines(p.model_map, '='), model_allowlist: p.model_allowlist, balance_mode: p.balance_mode,
    balance_path: p.balance_path ?? '', balance_field: p.balance_field ?? '', balance_divisor: String(p.balance_divisor ?? 1), recheck_mode: p.recheck_mode,
    recheck_hours: String(p.recheck_hours ?? 6), test_model: p.test_model ?? '', parse_usage: p.parse_usage, supports_streaming: p.supports_streaming,
    timeout_ms: String(p.timeout_ms), stream_idle_timeout_ms: String(p.stream_idle_timeout_ms), max_concurrency: String(p.max_concurrency),
    cb_failure_threshold: String(p.cb_failure_threshold), cb_cooldown_s: String(p.cb_cooldown_s), extra_headers_text: lines(p.extra_headers, ': '),
    drop_codes: p.drop_codes ?? '', drop_message: p.drop_message ?? '', enabled: p.enabled,
  };
}

function parseKeyValueLines(text: string, sep: '=' | ':'): Record<string, string> {
  const out: Record<string, string> = Object.create(null);
  for (const rawLine of text.split('\n')) {
    const line = rawLine.trim();
    if (!line || line.startsWith('#')) continue;
    const idx = line.indexOf(sep);
    if (idx > 0) {
      const k = line.slice(0, idx).trim(); const v = line.slice(idx + 1).trim();
      if (k && (v || sep === ':')) out[k] = v;
    }
  }
  return out;
}

const PROVIDER_TYPES = [
  { value: 'relay', label: 'Third-party relay' }, { value: 'openai', label: 'OpenAI compatible' }, { value: 'anthropic', label: 'Anthropic compatible' },
  { value: 'openai-responses', label: 'OpenAI Responses' }, { value: 'custom', label: 'Custom' },
];
const KEY_STRATEGIES = [ { value: 'sequential', label: 'Sequential' }, { value: 'round_robin', label: 'Round-robin' }, { value: 'weighted', label: 'Weighted' } ];
const PROTOCOL_MODES = [ { value: 'passthrough', label: 'Passthrough' }, { value: 'translate', label: 'Translate between OpenAI and Anthropic' } ];
const BALANCE_MODES = [ { value: 'standard', label: 'Standard OpenAI/new-api' }, { value: 'custom', label: 'Custom JSON endpoint' }, { value: 'none', label: 'None' } ];
const RECHECK_MODES = [
  { value: 'auto', label: 'Automatic (balance, then one-token test)' }, { value: 'balance', label: 'Balance only' }, { value: 'manual', label: 'Manual only' },
];
interface ConnectionResult { ok: boolean; count?: number; status?: number; message?: string; ms: number; }
interface BalanceResult { key_id: number; supported: boolean; balance: number | null; error: string | null; }
interface ProviderResults { models?: string[]; balances?: BalanceResult[]; error?: string; }
type RowAction = 'models' | 'balances' | 'status' | 'delete';
function ProviderCheckbox({ label, value, onChange }: { label: string; value: boolean; onChange: (selected: boolean) => void; }) {
  return (<Checkbox className="min-h-11" isSelected={value} onChange={onChange}>
    <Checkbox.Control><Checkbox.Indicator /></Checkbox.Control>
    <Checkbox.Content><Label>{label}</Label></Checkbox.Content></Checkbox>);
}

export function ProvidersPage() {
  const { rows: providers, state: listState, error: listError, reload: load, remove, update: updateList } = useCollection('providers');
  const addButton = useRef<HTMLButtonElement>(null); const menuButtons = useMenuButtons();
  const deletion = useRemoval<ProviderDTO>(addButton);
  const { formId, modalOpen, editing, draft: form, setDraft: setForm, field, formError, setFormError, open, close } =
    useEditor<ProviderDTO, ProviderFormState>(addButton, emptyForm);
  const save = useOperation<'save'>(); const saving = !!save.pending;
  const { pending, busy, run } = useOperations<RowAction>();
  const [notice, setNotice] = useState(''); const [connection, setConnection] = useState<ConnectionResult | 'pending' | { error: string } | null>(null);
  const [results, setResults] = useState<Record<number, ProviderResults>>({}); const connectionRequest = useRef<AbortController | null>(null);
  useEffect(() => () => connectionRequest.current?.abort(), []);
  const resetConnection = () => { connectionRequest.current?.abort(); connectionRequest.current = null; };
  const connectionField = (key: 'base_url' | 'extra_headers_text' | 'keys') => ({
    value: form[key],
    onChange: (value: string) => {
      resetConnection();
      setConnection(null);
      field(key).onChange(value);
    },
  });
  const openForm = (provider: ProviderDTO | null, element: Element | null) => {
    if (save.busy() || (provider && busy(provider.id))) return;
    open(provider, element, provider ? formFromProvider(provider) : emptyForm);
    setConnection(null);
  };
  const closeForm = () => { resetConnection(); close(); setForm(emptyForm); };
  const toggleFormat = (format: WireFormat, selected: boolean) => {
    setForm((current) => {
      const formats = selected ? [...current.formats, format] : current.formats.filter((item) => item !== format);
      return formats.length ? { ...current, formats } : current;
    });
  };
  const testConnection = async () => {
    if (connectionRequest.current || save.busy()) return;
    const request = new AbortController();
    connectionRequest.current = request;
    setConnection('pending');
    try {
      const reply = await api.post<ConnectionResult>('/providers/test-connection', {
        base_url: form.base_url, extra_headers: parseKeyValueLines(form.extra_headers_text, ':'), keys: form.keys || undefined, provider_id: editing?.id,
      }, { signal: request.signal });
      if (!request.signal.aborted) setConnection(reply);
    } catch (error) { if (!request.signal.aborted) setConnection({ error: (error as Error).message }); } finally {
      if (connectionRequest.current === request) connectionRequest.current = null;
    }
  };
  const handleSave = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (save.busy() || connectionRequest.current) return;
    void save.run('save', async (signal) => {
      setFormError('');
      const original = editing ? formFromProvider(editing) : null;
      const payload = {
        name: form.name, provider_type: form.provider_type, base_url: form.base_url, formats: form.formats, protocol_mode: form.protocol_mode,
        key_strategy: form.key_strategy, ...(form.model_map_text !== original?.model_map_text && { model_map: parseKeyValueLines(form.model_map_text, '=') }),
        model_allowlist: form.model_allowlist, balance_mode: form.balance_mode, balance_path: editing ? form.balance_path : form.balance_path || null,
        balance_field: editing ? form.balance_field : form.balance_field || null, balance_divisor: Number(form.balance_divisor) || 1,
        recheck_mode: form.recheck_mode, recheck_hours: Number(form.recheck_hours) || 6, test_model: editing ? form.test_model : form.test_model || null,
        parse_usage: form.parse_usage, supports_streaming: form.supports_streaming, timeout_ms: Number(form.timeout_ms) || 60000,
        stream_idle_timeout_ms: Number(form.stream_idle_timeout_ms) || 90000, max_concurrency: Number(form.max_concurrency) || 0,
        cb_failure_threshold: form.cb_failure_threshold.trim() === '' || !Number.isFinite(Number(form.cb_failure_threshold)) ? 0 : Number(form.cb_failure_threshold),
        cb_cooldown_s: Number(form.cb_cooldown_s) || 60,
        ...(form.extra_headers_text !== original?.extra_headers_text && { extra_headers: parseKeyValueLines(form.extra_headers_text, ':') }),
        drop_codes: form.drop_codes, drop_message: form.drop_message, enabled: form.enabled,
        ...(!editing && { keys: form.keys, alias_prefix: form.alias_prefix || undefined, add_to_default: form.add_to_default }),
      };
      if (editing) { await api.put('/providers/' + editing.id, payload); } else {
        const result = await api.post<{ id: number; models_error: string | null }>('/providers', payload);
        const modelsError = result.models_error;
        if (!signal.aborted && modelsError) { setResults((current) => ({ ...current, [result.id]: { error: 'Initial model discovery: ' + modelsError } })); }
      }
      if (signal.aborted) return;
      setNotice(editing ? 'Provider updated.' : 'Provider created.');
      closeForm();
      await load();
    }, setFormError);
  };
  const runRowAction = (provider: ProviderDTO, action: RowAction) => run(provider.id, action, async (signal) => {
    const id = provider.id;
    setResults((current) => ({ ...current, [id]: { ...current[id], error: undefined } })); setNotice('');
    const path = '/providers/' + id; const diagnosticOptions = { signal };
    try {
      if (action === 'models') {
        const { models } = await api.post<{ models: string[] }>(path + '/fetch-models', undefined, diagnosticOptions);
        if (!signal.aborted) setResults((current) => ({ ...current, [id]: { ...current[id], models } }));
      } else if (action === 'balances') {
        const { results: balances } = await api.post<{ results: BalanceResult[] }>(path + '/check-balances', undefined, diagnosticOptions);
        if (!signal.aborted) setResults((current) => ({ ...current, [id]: { ...current[id], balances } }));
      } else if (action === 'status') {
        await api.put(path, { enabled: !provider.enabled });
        if (!signal.aborted) {
          updateList((current) => current.map((row) => row.id === id ? { ...row, enabled: !provider.enabled } : row));
          setNotice(provider.name + (provider.enabled ? ' disabled.' : ' enabled.'));
        }
      } else {
        await api.del(path);
        if (!signal.aborted) { remove(id); setNotice(provider.name + ' deleted.'); }
      }
      if (!signal.aborted) await load();
    } catch (error) {
      if (signal.aborted) return;
      const message = (error as Error).message;
      if (action === 'delete') throw error;
      const operationLabel = { models: 'Fetch models', balances: 'Check balances', status: 'Update status' }[action];
      setResults((current) => ({ ...current, [id]: { ...current[id], error: operationLabel + ': ' + message } }));
    }
  });
  const columns: ConsoleTableColumn<ProviderDTO>[] = [
    { key: 'provider', label: 'Provider', isRowHeader: true, render: (provider) => (<div className="w-48 space-y-1 wrap-anywhere">
      <p className="font-semibold">{provider.name}</p>
      <p className="text-sm text-muted">{PROVIDER_TYPES.find((type) => type.value === provider.provider_type)?.label ?? provider.provider_type}</p>
      <p className="font-mono text-sm text-muted">{provider.base_url}</p></div>) },
    { key: 'status', label: 'Status', render: (provider) => (<div className="space-y-2">
      <Chip color={provider.enabled ? 'success' : 'default'} variant="soft">{provider.enabled ? 'Enabled' : 'Disabled'}</Chip>
      {provider.cb_failure_threshold <= 0 ? (<p className="text-sm text-muted">Circuit breaker off</p>
      ) : provider.circuit ? (<p className="text-sm text-muted">Circuit {provider.circuit.state.replace('_', ' ')}</p>
      ) : <p className="text-sm text-muted">Circuit status unavailable</p>}</div>) },
    { key: 'configuration', label: 'Configuration', render: (provider) => (<div className="w-52 space-y-1 text-sm">
      <p>{provider.key_strategy} · {provider.protocol_mode}</p>
      {provider.model_allowlist ? <p>Strict allowlist</p> : null}
      {!provider.supports_streaming ? <p>Non-streaming</p> : null}
      <p className="wrap-anywhere font-mono text-muted">{provider.formats.join(', ')}</p></div>) },
    { key: 'activity', label: 'Activity', render: (provider) => (<div className="w-36 text-sm tabular-nums">
        <p>{provider.keys.filter((key) => key.status === 'active').length} of {provider.keys.length} keys active</p>
        <p>{provider.models.length} models · {fmtMs(provider.timeout_ms)}</p>
        {provider.routes.length ? <p className="wrap-anywhere">Routes: {provider.routes.join(', ')}</p> : null}</div>) },
    { key: 'actions', label: 'Actions', render: (provider) => {
      const operation = pending[provider.id]; const outcome = results[provider.id];
      const actions: ConsoleAction[] = [...(provider.balance_mode === 'none' ? [] : [{ id: 'balances', label: 'Check Balances' }]),
        { id: 'status', label: provider.enabled ? 'Disable' : 'Enable' }, { id: 'edit', label: 'Edit' }, { id: 'delete', label: 'Delete', variant: 'danger' },
      ];
      return (<div className="w-56 space-y-2">
        <div className="flex gap-2">
          <Button className="min-h-11" isDisabled={Boolean(operation) || !provider.keys.length} isPending={operation === 'models'}
            onPress={() => void runRowAction(provider, 'models')} variant="outline">Models</Button>
          <ConsoleActionsMenu accessibleLabel={'More actions for ' + provider.name} actions={actions} isDisabled={Boolean(operation)} label="More"
            triggerRef={menuButtons.ref(provider.id)} onAction={(id) => {
              if (id === 'edit') openForm(provider, menuButtons.get(provider.id));
              else if (id === 'delete' && !busy(provider.id)) deletion.open(provider, menuButtons.get(provider.id));
              else if (id === 'balances' || id === 'status') void runRowAction(provider, id);
            }} /></div>
        {!provider.keys.length ? <p className="text-sm text-muted">Add an API key to fetch models.</p> : null}
        {provider.balance_mode === 'none' ? <p className="text-sm text-muted">Balance checks unsupported by configuration.</p> : null}
        <div aria-live="polite" className="space-y-2 text-sm wrap-anywhere">
          {operation === 'models' ? <p>Fetching models…</p> : null}
          {operation === 'balances' ? <p>Checking balances…</p> : null}
          {operation === 'status' ? <p>Updating status…</p> : null}
          {outcome?.error ? <p className="text-danger">{outcome.error}</p> : null}
          {outcome?.models ? (<div>
            <p>Fetched {outcome.models.length} models.</p>
            {outcome.models.length ? <ul className="font-mono text-muted">
              {outcome.models.map((model, index) => <li key={index}>{model}</li>)}
            </ul> : null}
          </div>) : null}
          {outcome?.balances ? (<div>
            <p>Checked {outcome.balances.length} key balances.</p>
            <ul>
              {outcome.balances.map((result) => {
                const key = provider.keys.find((entry) => entry.id === result.key_id);
                const name = key?.alias || key?.key_hint || 'Key ' + result.key_id;
                const value = result.error || (!result.supported ? 'Unsupported' : result.balance ?? 'No balance returned');
                return <li key={result.key_id}>{name}: {value}</li>;
              })}
            </ul></div>) : null}
        </div></div>);
    } },
  ];
  return (<div className="space-y-4">
    <ConsolePageHeader title="Providers" description="Configure upstream connections, model mappings, and key selection." actions={<>
          <Button className="min-h-11" onPress={() => void load()} variant="outline">Refresh</Button>
          <Button className="min-h-11 [--button-fg:var(--eclipse)]" ref={addButton} onPress={(event) => openForm(null, event.target)}>Add Provider</Button>
        </>} />
    {notice ? <p className="wrap-anywhere text-sm" role="status">{notice}</p> : null}
    <ConsoleDataRegion label="Providers" state={listState} columns={columns} rows={providers} rowKey={(provider) => provider.id} emptyState={{
        kind: 'empty', title: 'No providers yet', description: 'Add an upstream provider to start routing traffic.',
        action: <Button onPress={(event) => openForm(null, event.target)} variant="outline">Add First Provider</Button>,
      }} statusMessage={listState === 'error' ? "Couldn't load providers. Check that the gateway is running, then retry. " + listError
        : listState === 'stale' ? 'Refresh failed. Showing the last successful results. ' + listError : undefined} onRetry={() => void load()} />
    <ConsoleModal open={modalOpen} onOpenChange={(open) => { if (!open && !save.busy()) closeForm(); }} dismissable={!saving}
      title={editing ? 'Edit provider' : 'Add Provider'} footer={<ConsoleFormActions form={formId} submitLabel={editing ? 'Save Changes' : 'Create Provider'}
        isPending={saving} isSubmitDisabled={connection === 'pending'} onCancel={closeForm} />}>
      <ConsoleForm id={formId} onSubmit={handleSave} isPending={saving} isSubmitDisabled={connection === 'pending'}>
        {formError ? <ConsoleFeedback state="error" title="Couldn't save provider. Your edits are still available." description={formError} /> : null}
        <ConsoleTextField label="Provider name" isRequired {...field('name')} />
        <ConsoleSelect label="Provider type" options={PROVIDER_TYPES.some((option) => option.value === form.provider_type)
            ? PROVIDER_TYPES : [...PROVIDER_TYPES, { value: form.provider_type, label: form.provider_type }]} {...field('provider_type')} />
        <div className="flex flex-wrap items-end gap-2">
          <div className="min-w-40 flex-1"><ConsoleTextField label="Upstream base URL" isRequired type="url" {...connectionField('base_url')} /></div>
          <Button className="min-h-11" isDisabled={!form.base_url.trim() || (!form.keys.trim() && !editing?.keys.length) || connection === 'pending'}
            isPending={connection === 'pending'} onPress={() => void testConnection()} type="button" variant="outline">Test</Button></div>
        <p className="text-sm text-muted">
          Use the upstream base URL, with or without a trailing /v1. A key is required to test.
        </p>
        {connection === 'pending' ? <ConsoleFeedback state="loading" title="Testing connection…" /> : null}
        {connection && connection !== 'pending' && (
          'error' in connection ? <ConsoleFeedback state="error" title="Connection request failed." description={connection.error} />
            : <p className="wrap-anywhere text-sm" role="status">
                {connection.ok ? 'Connected. Found ' + (connection.count ?? 0) + ' models.'
                  : 'Connection failed' + (connection.status ? ' (HTTP ' + connection.status + ')' : '') + '. ' + (connection.message ?? '')}
                {' '}{fmtMs(connection.ms)}</p>)}
        <fieldset className="space-y-2"><legend className="text-sm font-semibold">Wire formats</legend>
          <div className="flex flex-wrap gap-x-4 gap-y-2">
            {ALL_FORMATS.map((format) => (
              <Checkbox className="min-h-11" isDisabled={form.formats.length === 1 && form.formats.includes(format)} isSelected={form.formats.includes(format)}
                key={format} onChange={(selected) => toggleFormat(format, selected)}>
                <Checkbox.Control><Checkbox.Indicator /></Checkbox.Control>
                <Checkbox.Content><Label className="font-mono">{format}</Label></Checkbox.Content></Checkbox>))}
          </div></fieldset>
        <div className="grid gap-4 sm:grid-cols-2">
          <ConsoleSelect label="Key selection strategy" options={KEY_STRATEGIES} value={form.key_strategy} onChange={(value) => field('key_strategy').onChange(value as KeyStrategy)} />
          <ConsoleSelect label="Protocol mode" options={PROTOCOL_MODES} value={form.protocol_mode} onChange={(value) => field('protocol_mode').onChange(value as ProtocolMode)} />
        </div>
        <ConsoleTextarea label="Model mapping" description="Use client=upstream, one mapping per line. Supports * and ? globs." {...field('model_map_text')} />
        <ProviderCheckbox label="Strict model allowlist" {...field('model_allowlist')} />
        <div className="space-y-1"><ProviderCheckbox label="Supports streaming" {...field('supports_streaming')} />
          <p className="text-sm text-muted">
            Disable when this provider or its models do not support upstream SSE streaming. Streaming client requests will be sent upstream with stream=false and converted back to SSE.
          </p></div>
        {!editing ? (<>
            <ConsoleTextarea label="Initial API keys" description="Separate keys with newlines or commas." {...connectionField('keys')} />
            <ConsoleTextField label="Alias prefix (optional)" {...field('alias_prefix')} />
            <ProviderCheckbox label="Add to the default route" {...field('add_to_default')} /></>) : null}
        <Disclosure className="border-t border-separator pt-2">
          <Disclosure.Heading><Disclosure.Trigger className="min-h-11">Advanced options<Disclosure.Indicator /></Disclosure.Trigger></Disclosure.Heading>
          <Disclosure.Content><Disclosure.Body className="space-y-4 pb-2">
              <div className="grid gap-4 sm:grid-cols-2"><ConsoleTextField label="Timeout (ms)" type="number" min={1000} max={300000} {...field('timeout_ms')} />
                <ConsoleTextField label="Stream idle timeout (ms)" type="number" min={5000} max={600000} {...field('stream_idle_timeout_ms')} />
                <ConsoleTextField label="Max concurrency" description="0 means uncapped." type="number" min={0} max={10000} {...field('max_concurrency')} />
                <ConsoleTextField label="Circuit failure threshold" description="0 disables circuit breaker isolation." type="number" min={0} max={100} {...field('cb_failure_threshold')} />
                <ConsoleTextField label="Circuit cooldown (seconds)" type="number" min={5} max={3600} {...field('cb_cooldown_s')} /></div>
              <div className="grid gap-4 sm:grid-cols-2">
                <ConsoleSelect label="Balance mode" options={BALANCE_MODES} value={form.balance_mode} onChange={(value) => field('balance_mode').onChange(value as BalanceMode)} />
                <ConsoleSelect label="Recheck mode" options={RECHECK_MODES} value={form.recheck_mode} onChange={(value) => field('recheck_mode').onChange(value as RecheckMode)} />
                <ConsoleTextField label="Recheck interval (hours)" type="number" min={0.25} max={720} step="any" {...field('recheck_hours')} />
                <ConsoleTextField label="Test model" {...field('test_model')} />
                {form.balance_mode === 'custom' ? (<>
                    <ConsoleTextField label="Balance path" {...field('balance_path')} />
                    <ConsoleTextField label="Balance JSON field path" {...field('balance_field')} />
                    <ConsoleTextField label="Balance divisor" type="number" min={1e-9} max={1e12} step="any" {...field('balance_divisor')} /></>) : null}</div>
              <ConsoleTextarea label="Custom HTTP headers" description="Use Name: Value, one header per line." {...connectionField('extra_headers_text')} />
              <div className="grid gap-4 sm:grid-cols-2">
                <ConsoleTextField label="Auto-drop HTTP status codes" description="For example, 401,403." {...field('drop_codes')} />
                <ConsoleTextField label="Auto-drop body substring (optional)" {...field('drop_message')} /></div>
              <div className="flex flex-wrap gap-4"><ProviderCheckbox label="Parse token usage" {...field('parse_usage')} />
                <ProviderCheckbox label="Enabled" {...field('enabled')} /></div></Disclosure.Body></Disclosure.Content></Disclosure></ConsoleForm></ConsoleModal>
    <ConsoleConfirmDialog {...deletion.dialog((provider) => runRowAction(provider, 'delete'))} title="Delete provider?"
      description={'Delete provider "' + (deletion.target?.name ?? '') + '" and all its API keys? This cannot be undone.'} confirmLabel="Delete provider"
      cancelLabel="Keep provider" /></div>);
}
