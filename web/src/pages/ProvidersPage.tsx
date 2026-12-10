import { useCallback, useEffect, useRef, useState } from 'react';
import type { FormEvent } from 'react';
import { Button, Checkbox, Chip, Label } from '@heroui/react';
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
  ConsoleDataRegion,
  ConsoleFeedback,
  ConsoleForm,
  ConsoleModal,
  ConsolePageHeader,
  ConsoleSelect,
  ConsoleTextField,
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

const PROVIDER_TYPES = [
  { value: 'relay', label: 'Third-party relay' },
  { value: 'openai', label: 'OpenAI compatible' },
  { value: 'anthropic', label: 'Anthropic compatible' },
  { value: 'openai-responses', label: 'OpenAI Responses' },
  { value: 'custom', label: 'Custom' },
];

export function ProvidersPage() {
  const [providers, setProviders] = useState<ProviderDTO[]>([]);
  const [listState, setListState] = useState<'loading' | 'ready' | 'error'>('loading');
  const [listError, setListError] = useState('');
  const [modalOpen, setModalOpen] = useState(false);
  const [editing, setEditing] = useState<ProviderDTO | null>(null);
  const [form, setForm] = useState<ProviderFormState>(emptyForm);
  const [saving, setSaving] = useState(false);
  const [formError, setFormError] = useState('');
  const [notice, setNotice] = useState('');
  const listRequest = useRef<AbortController | null>(null);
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
      setProviders(result.providers);
      setListState('ready');
      return result.providers;
    } catch (error) {
      if (request.signal.aborted) return;
      setListError((error as Error).message);
      setListState('error');
    }
  }, []);

  useEffect(() => {
    void load();
    return () => {
      lifetime.current += 1;
      listRequest.current?.abort();
    };
  }, [load]);

  const update = <K extends keyof ProviderFormState>(field: K, value: ProviderFormState[K]) => {
    setForm((current) => ({ ...current, [field]: value }));
  };

  const openForm = (provider: ProviderDTO | null, element: Element | null) => {
    opener.current = element instanceof HTMLElement ? element : null;
    setEditing(provider);
    setForm(provider ? formFromProvider(provider) : emptyForm());
    setFormError('');
    setModalOpen(true);
  };

  const closeForm = () => {
    setModalOpen(false);
    setForm(emptyForm());
    requestAnimationFrame(() => opener.current?.focus());
  };

  const toggleFormat = (format: WireFormat, selected: boolean) => {
    setForm((current) => {
      const formats = selected ? [...current.formats, format] : current.formats.filter((item) => item !== format);
      return formats.length ? { ...current, formats } : current;
    });
  };

  const handleSave = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (saveOperation.current) return;
    const generation = lifetime.current;
    const operation = Symbol();
    saveOperation.current = operation;
    setSaving(true);
    setFormError('');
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

      if (editing) await api.put('/providers/' + editing.id, payload);
      else await api.post<{ id: number }>('/providers', payload);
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

  const fetchModels = async (provider: ProviderDTO) => {
    const generation = lifetime.current;
    try {
      const result = await api.post<{ models: string[] }>('/providers/' + provider.id + '/fetch-models');
      if (generation !== lifetime.current) return;
      setNotice('Fetched ' + result.models.length + ' models for ' + provider.name + '.');
      await load();
    } catch (error) {
      if (generation === lifetime.current) setNotice((error as Error).message);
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
      <Chip color={provider.enabled ? 'success' : 'default'} variant="soft">
        {provider.enabled ? 'Enabled' : 'Disabled'}
      </Chip>
    ) },
    { key: 'configuration', label: 'Configuration', render: (provider) => (
      <div className="w-52 space-y-1 text-sm">
        <p>{provider.key_strategy} · {provider.protocol_mode}</p>
        <p className="wrap-anywhere font-mono text-muted">{provider.formats.join(', ')}</p>
      </div>
    ) },
    { key: 'activity', label: 'Activity', render: (provider) => (
      <div className="w-36 text-sm tabular-nums">
        <p>{provider.keys.filter((key) => key.status === 'active').length} of {provider.keys.length} keys active</p>
        <p>{provider.models.length} models · {fmtMs(provider.timeout_ms)}</p>
      </div>
    ) },
    { key: 'actions', label: 'Actions', render: (provider) => (
      <div className="flex gap-2">
        <Button className="min-h-11" onPress={() => void fetchModels(provider)} variant="outline">Models</Button>
        <ConsoleActionsMenu
          accessibleLabel={'More actions for ' + provider.name}
          actions={[{ id: 'edit', label: 'Edit' }]}
          label="More"
          onAction={() => openForm(provider, document.activeElement as HTMLElement)}
        />
      </div>
    ) },
  ];

  return (
    <div className="space-y-4">
      <ConsolePageHeader
        title="Providers"
        description="Configure upstream connections, model mappings, and key selection."
        actions={
          <>
            <Button className="min-h-11" onPress={() => void load()} variant="outline">Refresh</Button>
            <Button className="min-h-11" onPress={(event) => openForm(null, event.target)}>Add Provider</Button>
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
        statusMessage={listState === 'error' ? listError : undefined}
        onRetry={() => void load()}
      />
      <ConsoleModal
        open={modalOpen}
        onOpenChange={(open) => { if (!open && !saveOperation.current) closeForm(); }}
        dismissable={!saving}
        title={editing ? 'Edit provider' : 'Add Provider'}
      >
        <ConsoleForm
          onSubmit={(event) => void handleSave(event)}
          submitLabel={editing ? 'Save Changes' : 'Create Provider'}
          isPending={saving}
          cancelAction={<Button isDisabled={saving} onPress={closeForm} variant="tertiary">Cancel</Button>}
        >
          {formError ? <ConsoleFeedback state="error" title="Couldn't save provider. Your edits are still available." description={formError} /> : null}
          <ConsoleTextField label="Provider name" isRequired value={form.name} onChange={(value) => update('name', value)} />
          <ConsoleSelect
            label="Provider type"
            options={PROVIDER_TYPES}
            value={form.provider_type}
            onChange={(value) => update('provider_type', value)}
          />
          <ConsoleTextField
            label="Upstream base URL"
            description="Use the upstream base URL, with or without a trailing /v1."
            isRequired
            type="url"
            value={form.base_url}
            onChange={(value) => update('base_url', value)}
          />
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
        </ConsoleForm>
      </ConsoleModal>
    </div>
  );
}
