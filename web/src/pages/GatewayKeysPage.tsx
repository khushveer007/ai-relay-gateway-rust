import { useCallback, useEffect, useId, useRef, useState, type FormEvent } from 'react';
import { Button, Checkbox, Chip, Form, Label } from '@heroui/react';
import { Copy, Plus, Trash2 } from 'lucide-react';
import { api, type GatewayKeyDTO, type ProviderDTO, type RouteDTO } from '@/lib/api';
import { fmtDateTime, fmtRelative } from '@/lib/format';
import {
  ConsoleActionsMenu,
  ConsoleConfirmDialog,
  ConsoleDataRegion,
  ConsoleFeedback,
  ConsoleModal,
  ConsolePageHeader,
  ConsoleSelect,
  ConsoleTextField,
  type ConsoleTableColumn,
} from '@/components/console-ui';

interface GatewayKeyDraft {
  name: string;
  route: string;
  rpm: string;
  concurrency: string;
  spendLimit: string;
  enabled: boolean;
  keepDisabled: boolean;
}

interface ModelMappingDraft {
  pattern: string;
  providerId: string;
  model: string;
}

const automaticRoute = { value: 'auto', label: 'Auto (match by model pattern → default)' };
const emptyDraft: GatewayKeyDraft = { name: '', route: automaticRoute.value, rpm: '', concurrency: '', spendLimit: '', enabled: true, keepDisabled: false };
const exampleKey = 'sk-gw-your-gateway-key';
const usdWholeFormatter = new Intl.NumberFormat(undefined, {
  style: 'currency',
  currency: 'USD',
  maximumFractionDigits: 0,
});
const decimalSeparator = new Intl.NumberFormat(undefined, { minimumFractionDigits: 1 })
  .formatToParts(1.1)
  .find((part) => part.type === 'decimal')?.value ?? '.';

function nanoUsd(value: string) {
  const nanoDollars = BigInt(value);
  const wholeDollars = nanoDollars / 1_000_000_000n;
  let fraction = (nanoDollars % 1_000_000_000n).toString().padStart(9, '0').replace(/0+$/, '');
  fraction = fraction.padEnd(2, '0');
  const parts = usdWholeFormatter.formatToParts(wholeDollars);
  const lastNumberPart = parts.reduce((last, part, index) =>
    part.type === 'integer' || part.type === 'group' ? index : last, -1);
  parts.splice(lastNumberPart + 1, 0, { type: 'decimal', value: decimalSeparator }, { type: 'fraction', value: fraction });
  return parts.map((part) => part.value).join('');
}

function nanoUsdInput(value: string | null) {
  if (value === null) return '';
  const nanoDollars = BigInt(value);
  const wholeDollars = nanoDollars / 1_000_000_000n;
  const fraction = (nanoDollars % 1_000_000_000n).toString().padStart(9, '0').replace(/0+$/, '');
  return fraction ? `${wholeDollars}.${fraction}` : wholeDollars.toString();
}

function nanoUsdRemaining(limit: string, spent: string) {
  const remaining = BigInt(limit) - BigInt(spent);
  return nanoUsd((remaining > 0n ? remaining : 0n).toString());
}

export function GatewayKeysPage() {
  const [keys, setKeys] = useState<GatewayKeyDTO[]>([]);
  const [keyState, setKeyState] = useState<'loading' | 'ready' | 'error' | 'stale'>('loading');
  const [keyError, setKeyError] = useState('');
  const [routes, setRoutes] = useState<RouteDTO[]>([]);
  const [providers, setProviders] = useState<ProviderDTO[]>([]);
  const [routesLoading, setRoutesLoading] = useState(true);
  const [routeError, setRouteError] = useState('');
  const [providerError, setProviderError] = useState('');
  const [modelMappings, setModelMappings] = useState<ModelMappingDraft[]>([]);
  const [modalOpen, setModalOpen] = useState(false);
  const [editing, setEditing] = useState<GatewayKeyDTO | null>(null);
  const [draft, setDraft] = useState(emptyDraft);
  const [newKeySecret, setNewKeySecret] = useState<string | null>(null);
  const [pending, setPending] = useState<'save' | 'revoke' | null>(null);
  const [formError, setFormError] = useState('');
  const [notice, setNotice] = useState('');
  const [revokeTarget, setRevokeTarget] = useState<GatewayKeyDTO | null>(null);
  const [revokeError, setRevokeError] = useState('');
  const formId = useId();
  const readRequests = useRef<Partial<Record<'keys' | 'routes' | 'providers', AbortController>>>({});
  const writeRequest = useRef<AbortController | null>(null);
  const keysLoaded = useRef(false);
  const opener = useRef<HTMLElement | null>(null);
  const createButton = useRef<HTMLButtonElement>(null);
  const moreButtons = useRef(new Map<number, HTMLButtonElement>());
  const revealMessage = useRef<HTMLParagraphElement>(null);
  const saving = pending === 'save';

  const load = useCallback(async (scope: 'keys' | 'routes' | 'providers') => {
    readRequests.current[scope]?.abort();
    const request = new AbortController();
    readRequests.current[scope] = request;
    const options = { signal: request.signal };
    if (scope === 'keys') {
      setKeyState('loading');
      setKeyError('');
      try {
        const result = await api.get<{ keys: GatewayKeyDTO[] }>('/gateway-keys', options);
        if (request.signal.aborted) return;
        keysLoaded.current = true;
        setKeys(result.keys);
        setKeyState('ready');
      } catch (error) {
        if (request.signal.aborted) return;
        setKeyError((error as Error).message);
        setKeyState(keysLoaded.current ? 'stale' : 'error');
      }
      return;
    }

    if (scope === 'providers') {
      setProviderError('');
      try {
        const result = await api.get<{ providers: ProviderDTO[] }>('/providers', options);
        if (!request.signal.aborted) setProviders(result.providers);
      } catch (error) {
        if (!request.signal.aborted) setProviderError((error as Error).message);
      }
      return;
    }

    setRoutesLoading(true);
    setRouteError('');
    try {
      const result = await api.get<{ routes: RouteDTO[] }>('/routes', options);
      if (!request.signal.aborted) setRoutes(result.routes);
    } catch (error) {
      if (!request.signal.aborted) setRouteError((error as Error).message);
    } finally {
      if (!request.signal.aborted) setRoutesLoading(false);
    }
  }, []);

  useEffect(() => {
    void load('keys');
    void load('routes');
    void load('providers');
    return () => {
      Object.values(readRequests.current).forEach((request) => request.abort());
      writeRequest.current?.abort();
    };
  }, [load]);

  useEffect(() => {
    if (newKeySecret) revealMessage.current?.focus();
  }, [newKeySecret]);

  const restoreFocus = () => requestAnimationFrame(() => {
    (opener.current?.isConnected ? opener.current : createButton.current)?.focus();
  });

  const openForm = (key: GatewayKeyDTO | null, target: Element) => {
    if (writeRequest.current) return;
    opener.current = target instanceof HTMLElement ? target : null;
    setEditing(key);
    setDraft(key ? {
      name: key.name,
      route: key.route_id === null ? automaticRoute.value : String(key.route_id),
      rpm: key.rpm_limit === null ? '' : String(key.rpm_limit),
      concurrency: key.max_concurrency === null ? '' : String(key.max_concurrency),
      spendLimit: nanoUsdInput(key.spend_limit_nano_usd),
      enabled: key.enabled,
      keepDisabled: false,
    } : emptyDraft);
    setModelMappings(key ? Object.entries(key.model_map ?? {}).map(([pattern, target]) => ({
      pattern,
      providerId: String(target.provider_id),
      model: target.model,
    })) : []);
    setFormError('');
    setModalOpen(true);
  };

  const closeForm = () => {
    setNewKeySecret(null);
    setModalOpen(false);
    restoreFocus();
  };

  const setField = <Field extends keyof GatewayKeyDraft>(field: Field, value: GatewayKeyDraft[Field]) => {
    setDraft((current) => ({ ...current, [field]: value }));
  };

  const saveKey = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (writeRequest.current) return;
    const completedMappings = modelMappings.filter((mapping) =>
      mapping.pattern.trim() || mapping.providerId || mapping.model.trim(),
    );
    if (completedMappings.some((mapping) =>
      !mapping.pattern.trim() || !mapping.providerId || !mapping.model.trim(),
    )) {
      setFormError('Complete or remove each model mapping row before saving.');
      return;
    }
    const patterns = completedMappings.map((mapping) => mapping.pattern.trim());
    if (new Set(patterns).size !== patterns.length) {
      setFormError('Each model pattern can only be mapped once.');
      return;
    }
    const request = new AbortController();
    writeRequest.current = request;
    setPending('save');
    setFormError('');
    const spendLimitChanged = !editing
      || draft.spendLimit.trim() !== nanoUsdInput(editing.spend_limit_nano_usd);
    // Only an explicit choice should override the server's automatic cap decision.
    const enabledUpdate = draft.keepDisabled ? false
      : editing && draft.enabled !== editing.enabled ? draft.enabled
      : undefined;
    const payload = {
      name: draft.name,
      route_id: draft.route === automaticRoute.value ? null : Number(draft.route),
      rpm_limit: draft.rpm.trim() === '' ? null : Number(draft.rpm),
      max_concurrency: draft.concurrency.trim() === '' ? null : Number(draft.concurrency),
      ...(spendLimitChanged
        ? { spend_limit_usd: draft.spendLimit.trim() === '' ? null : draft.spendLimit.trim() }
        : {}),
      ...(enabledUpdate === undefined ? {} : { enabled: enabledUpdate }),
      model_map: Object.fromEntries(completedMappings.map((mapping) => [mapping.pattern.trim(), {
        provider_id: Number(mapping.providerId),
        model: mapping.model.trim(),
      }])),
    };
    try {
      const options = { signal: request.signal };
      if (editing) {
        await api.put('/gateway-keys/' + editing.id, payload, options);
        if (request.signal.aborted) return;
        setNotice('Gateway key saved.');
        await load('keys');
        if (!request.signal.aborted) closeForm();
      } else {
        const result = await api.post<{ key: string }>('/gateway-keys', payload, options);
        if (request.signal.aborted) return;
        setNewKeySecret(result.key);
        setNotice('Gateway key created.');
        void load('keys');
      }
    } catch (error) {
      if (!request.signal.aborted) setFormError((error as Error).message);
    } finally {
      if (!request.signal.aborted) {
        writeRequest.current = null;
        setPending(null);
      }
    }
  };

  const openRevoke = (key: GatewayKeyDTO) => {
    if (writeRequest.current) return;
    opener.current = moreButtons.current.get(key.id) ?? null;
    setRevokeError('');
    setRevokeTarget(key);
  };

  const revokeKey = async () => {
    if (!revokeTarget || writeRequest.current) return;
    const request = new AbortController();
    writeRequest.current = request;
    setPending('revoke');
    setRevokeError('');
    try {
      await api.del('/gateway-keys/' + revokeTarget.id, { signal: request.signal });
      if (request.signal.aborted) return;
      setKeys((current) => current.filter((key) => key.id !== revokeTarget.id));
      opener.current = createButton.current;
      setNotice('Gateway key revoked.');
      await load('keys');
    } catch (error) {
      if (request.signal.aborted) return;
      setRevokeError((error as Error).message);
      throw error;
    } finally {
      if (!request.signal.aborted) {
        writeRequest.current = null;
        setPending(null);
      }
    }
  };

  const routeNames = new Map(routes.map((route) => [route.id, route.name]));
  const routeOptions = [automaticRoute, ...routes.map((route) => ({
    value: String(route.id),
    label: route.name + (route.is_default ? ' (default)' : ''),
  }))];
  if (!routeOptions.some(({ value }) => value === draft.route)) {
    routeOptions.push({ value: draft.route, label: 'Route #' + draft.route + ' (details unavailable)' });
  }

  const routeFeedback = routesLoading
    ? <ConsoleFeedback state="loading" title="Loading route bindings…" />
    : routeError
      ? <ConsoleFeedback state="partial" title="Some route binding details are unavailable." description={routeError} retryLabel="Retry routes" onRetry={() => void load('routes')} />
      : null;
  const providerFeedback = providerError
    ? <ConsoleFeedback state="partial" title="Provider model options are unavailable." description={providerError} retryLabel="Retry providers" onRetry={() => void load('providers')} />
    : null;
  const providerOptions = [
    ...providers.map((provider) => ({
      value: String(provider.id),
      label: provider.name + (provider.enabled ? '' : ' (disabled)'),
    })),
    ...[...new Set(modelMappings.map((mapping) => mapping.providerId))]
      .filter((id) => id && !providers.some((provider) => String(provider.id) === id))
      .map((id) => ({ value: id, label: 'Provider #' + id + ' (unavailable)' })),
  ];

  const updateModelMapping = (index: number, patch: Partial<ModelMappingDraft>) => {
    setModelMappings((current) => current.map((mapping, row) => row === index ? { ...mapping, ...patch } : mapping));
  };

  const columns: ConsoleTableColumn<GatewayKeyDTO>[] = [
    { key: 'name', label: 'Name', isRowHeader: true, render: (key) => <span className="block min-w-28 max-w-52 wrap-anywhere">{key.name}</span> },
    { key: 'prefix', label: 'Prefix', render: (key) => <code className="whitespace-nowrap text-xs">{key.key_prefix}…</code> },
    { key: 'models', label: 'Model Rules', render: (key) => <span>{Object.keys(key.model_map ?? {}).length || 'All route models'}</span> },
    {
      key: 'route', label: 'Route Binding', render: (key) => (
        <span className="block min-w-28 max-w-52 wrap-anywhere">
          {key.route_id === null ? 'Auto (model pattern)' : routeNames.get(key.route_id) ?? ('Route #' + key.route_id)}
        </span>
      ),
    },
    {
      key: 'limits', label: 'Limits', render: (key) => (
        <div className="whitespace-nowrap tabular-nums">
          <p>RPM {key.rpm_limit ?? 'unlimited'}</p>
          <p>Concurrency {key.max_concurrency ?? 'unlimited'}</p>
        </div>
      ),
    },
    {
      key: 'spend', label: 'Lifetime Spend', render: (key) => (
        <div className="whitespace-nowrap tabular-nums">
          <p>{nanoUsd(key.spend_total_nano_usd)} estimated</p>
          <p>Cap {key.spend_limit_nano_usd === null ? 'unlimited' : nanoUsd(key.spend_limit_nano_usd)}</p>
          {key.spend_limit_nano_usd === null ? null : (
            <p>{nanoUsdRemaining(key.spend_limit_nano_usd, key.spend_total_nano_usd)} remaining</p>
          )}
        </div>
      ),
    },
    {
      key: 'status', label: 'Status / Last Used', render: (key) => (
        <div className="space-y-1 whitespace-nowrap">
          <Chip
            className="[--chip-fg:var(--foreground)]"
            size="sm"
            variant="soft"
            color={key.enabled ? 'success' : key.disabled_reason === 'unknown_cost' ? 'danger' : key.disabled_reason === 'spend_limit' ? 'warning' : 'default'}
          >
            {key.enabled ? 'Enabled' : key.disabled_reason === 'unknown_cost' ? 'Unknown spend' : key.disabled_reason === 'spend_limit' ? 'Cap reached' : 'Disabled'}
          </Chip>
          {!key.enabled && key.disabled_reason === 'manual' ? <p>Manually disabled</p> : null}
          {key.last_used_at === null ? <p>Never used</p> : (
            <p>Last used <time dateTime={new Date(key.last_used_at).toISOString()} title={fmtDateTime(key.last_used_at)}>{fmtRelative(key.last_used_at)}</time></p>
          )}
        </div>
      ),
    },
    {
      key: 'actions', label: 'Actions', render: (key) => (
        <div className="flex gap-2">
          <Button aria-label={'Edit ' + key.name} className="min-h-11" isDisabled={pending !== null} onPress={(event) => openForm(key, event.target)} variant="outline">Edit</Button>
          <ConsoleActionsMenu
            label="More"
            accessibleLabel={'More actions for ' + key.name}
            isDisabled={pending !== null}
            triggerRef={(element) => {
              if (element) moreButtons.current.set(key.id, element);
              else moreButtons.current.delete(key.id);
            }}
            actions={[{ id: 'revoke', label: 'Revoke', variant: 'danger' }]}
            onAction={() => openRevoke(key)}
          />
        </div>
      ),
    },
  ];

  return (
    <div className="min-w-0 space-y-4">
      <ConsolePageHeader
        title="Gateway Keys"
        description="Issue client access keys with route bindings, model mappings, request limits, and lifetime spend caps."
        actions={
          <Button ref={createButton} className="min-h-11 [--button-fg:var(--eclipse)]" isDisabled={pending !== null} onPress={(event) => openForm(null, event.target)}>
            <Plus aria-hidden="true" className="size-4" /> Create Gateway Key
          </Button>
        }
      />
      {notice ? <p className="text-sm" role="status">{notice}</p> : null}
      {routeFeedback}
      <ConsoleDataRegion
        label="Gateway keys"
        state={keyState}
        columns={columns}
        rows={keys}
        rowKey={(key) => key.id}
        emptyState={{
          kind: 'empty',
          title: 'No gateway keys created yet',
          description: 'Create a key to let a client connect to this gateway.',
        }}
        statusMessage={keyState === 'stale' ? 'Gateway key refresh failed. Showing the last successful results. ' + keyError : keyError || undefined}
        onRetry={() => void load('keys')}
      />
      <ClientSetupExamples />

      <ConsoleModal
        open={modalOpen}
        onOpenChange={(open) => { if (!open && !writeRequest.current) closeForm(); }}
        dismissable={!saving}
        title={newKeySecret ? 'New Gateway Key Created (shown once)' : editing ? 'Edit Gateway Key' : 'Create Gateway Key'}
        footer={newKeySecret ? (
          <Button className="min-h-11 [--button-fg:var(--eclipse)]" onPress={closeForm}>Done</Button>
        ) : (
          <>
            <Button className="min-h-11" isDisabled={saving} onPress={closeForm} variant="tertiary">Cancel</Button>
            <Button className="min-h-11 [--button-fg:var(--eclipse)]" form={formId} isPending={saving} isDisabled={saving} type="submit">
              {saving ? (editing ? 'Saving…' : 'Generating…') : editing ? 'Save Gateway Key' : 'Generate Key'}
            </Button>
          </>
        )}
      >
        {newKeySecret ? (
          <div className="min-w-0 space-y-4">
            <p ref={revealMessage} tabIndex={-1} className="text-sm">Copy this key now. You cannot view it again after leaving this result.</p>
            <code className="block rounded-lg bg-surface-secondary p-3 text-sm wrap-anywhere">{newKeySecret}</code>
            {draft.spendLimit.trim() !== '' && Number(draft.spendLimit) === 0 ? (
              <ConsoleFeedback state="partial" title="This key has a $0 spend cap and is disabled." description="Raise its cap in the gateway key settings before using it." />
            ) : null}
            <CopyValue label="Copy Key" value={newKeySecret} />
            <ClientSetupExamples secret={newKeySecret} />
          </div>
        ) : (
          <Form className="w-full min-w-0" id={formId} aria-busy={saving} onSubmit={(event) => void saveKey(event)}>
            <fieldset className="w-full min-w-0 space-y-4" disabled={saving}>
              {formError ? <ConsoleFeedback state="error" title="Couldn't save gateway key. Your edits are still available." description={formError} /> : null}
              <ConsoleTextField label="Key Name" isRequired value={draft.name} onChange={(value) => setField('name', value)} />
              <ConsoleTextField
                label="Lifetime Spend Cap (USD)"
                description="Blank means unlimited. The estimate uses reported token usage and model prices. When a spend cap is set, a completed upstream request with unknown spend locks the key."
                min={0}
                step="any"
                type="number"
                value={draft.spendLimit}
                onChange={(value) => setField('spendLimit', value)}
              />
              {editing?.disabled_reason === 'unknown_cost' ? (
                <ConsoleFeedback
                  state="partial"
                  title="A completed upstream request had unknown spend."
                  description="Review usage and pricing before enabling this key again, or clear the spend cap."
                />
              ) : null}
              {editing?.disabled_reason === 'spend_limit' ? (
                <div className="rounded-lg bg-warning-soft px-3 py-2 text-sm text-warning-soft-foreground">
                  <p>Raising the cap above lifetime spend or clearing it re-enables this key unless you keep it disabled.</p>
                  <Checkbox className="min-h-11" isDisabled={saving} isSelected={draft.keepDisabled} onChange={(value) => setField('keepDisabled', value)}>
                    <Checkbox.Control><Checkbox.Indicator /></Checkbox.Control>
                    <Checkbox.Content><Label>Keep manually disabled</Label></Checkbox.Content>
                  </Checkbox>
                </div>
              ) : null}
              {routeFeedback}
              <ConsoleSelect label="Route Binding" value={draft.route} options={routeOptions} onChange={(value) => setField('route', value)} isDisabled={saving} />
              <section className="space-y-3 rounded-xl bg-surface-secondary p-4" aria-labelledby="gateway-model-mappings-title">
                <div>
                  <h2 id="gateway-model-mappings-title" className="font-semibold">Models for this key</h2>
                  <p className="mt-1 text-sm text-muted">Mappings select their provider directly. Other models use the selected route. Exact names take priority over patterns.</p>
                </div>
                {providerFeedback}
                {modelMappings.map((mapping, index) => {
                  const provider = providers.find((item) => String(item.id) === mapping.providerId);
                  const availableModels = provider?.models ?? [];
                  const modelOptions = availableModels.map((model) => ({ value: model, label: model }));
                  if (mapping.model && !availableModels.includes(mapping.model)) {
                    modelOptions.push({ value: mapping.model, label: mapping.model + ' (custom)' });
                  }
                  return (
                    <div key={index} className="grid min-w-0 gap-3 rounded-lg bg-surface p-3 sm:grid-cols-2 lg:grid-cols-[1fr_1fr_1fr_auto] lg:items-end">
                      <ConsoleTextField
                        label="Client model or pattern"
                        placeholder="gpt-6-luna or gpt-6-*"
                        value={mapping.pattern}
                        onChange={(value) => updateModelMapping(index, { pattern: value })}
                      />
                      <ConsoleSelect
                        label="Provider"
                        value={mapping.providerId}
                        options={providerOptions}
                        onChange={(value) => {
                          const selected = providers.find((item) => String(item.id) === value);
                          updateModelMapping(index, { providerId: value, model: selected?.models[0] ?? '' });
                        }}
                        isDisabled={saving}
                      />
                      {modelOptions.length > 0 ? (
                        <ConsoleSelect
                          label="Provider model"
                          value={mapping.model}
                          options={modelOptions}
                          onChange={(value) => updateModelMapping(index, { model: value })}
                          isDisabled={saving}
                        />
                      ) : (
                        <ConsoleTextField
                          label="Provider model"
                          description="Enter the model ID accepted by this provider."
                          value={mapping.model}
                          onChange={(value) => updateModelMapping(index, { model: value })}
                        />
                      )}
                      <Button
                        aria-label="Remove model mapping"
                        className="min-h-11"
                        isDisabled={saving}
                        onPress={() => setModelMappings((current) => current.filter((_, row) => row !== index))}
                        type="button"
                        variant="outline"
                      >
                        <Trash2 aria-hidden="true" className="size-4" /> <span className="sm:hidden lg:inline">Remove</span>
                      </Button>
                    </div>
                  );
                })}
                <Button
                  className="min-h-11"
                  isDisabled={saving || modelMappings.length >= 128}
                  onPress={() => {
                    const provider = providers.find((item) => item.enabled);
                    setModelMappings((current) => [...current, {
                      pattern: '',
                      providerId: provider ? String(provider.id) : '',
                      model: provider?.models[0] ?? '',
                    }]);
                  }}
                  type="button"
                  variant="outline"
                >
                  <Plus aria-hidden="true" className="size-4" /> Add model mapping
                </Button>
              </section>
              <div className="grid gap-4 sm:grid-cols-2">
                <ConsoleTextField label="Rate Limit (RPM)" description="Blank means unlimited." min={1} type="number" value={draft.rpm} onChange={(value) => setField('rpm', value)} />
                <ConsoleTextField label="Max Concurrency" description="Blank means unlimited." min={1} type="number" value={draft.concurrency} onChange={(value) => setField('concurrency', value)} />
              </div>
              {editing && editing.disabled_reason !== 'spend_limit' ? (
                <Checkbox className="min-h-11" isDisabled={saving} isSelected={draft.enabled} onChange={(value) => setField('enabled', value)}>
                  <Checkbox.Control><Checkbox.Indicator /></Checkbox.Control>
                  <Checkbox.Content>
                    <Label>{editing.disabled_reason === 'unknown_cost' ? 'Enable after reviewing unknown spend' : 'Enabled'}</Label>
                  </Checkbox.Content>
                </Checkbox>
              ) : null}
            </fieldset>
          </Form>
        )}
      </ConsoleModal>
      <ConsoleConfirmDialog
        open={Boolean(revokeTarget)}
        onOpenChange={(open) => { if (!open) { setRevokeTarget(null); restoreFocus(); } }}
        title="Revoke gateway key?"
        description={'Revoke and delete gateway key "' + (revokeTarget?.name ?? '') + '"? Clients using it will lose access.'}
        target=""
        effect=""
        confirmLabel="Revoke key"
        cancelLabel="Keep key"
        errorMessage={revokeError}
        isPending={pending === 'revoke'}
        onConfirm={revokeKey}
      />
    </div>
  );
}

function CopyValue({ value, label, accessibleLabel }: { value: string; label: string; accessibleLabel?: string }) {
  const [feedback, setFeedback] = useState('');
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(value);
      setFeedback('Copied.');
    } catch {
      setFeedback('Clipboard unavailable. You can select and copy the text.');
    }
  };

  return (
    <div className="flex flex-wrap items-center gap-2">
      <Button aria-label={accessibleLabel} className="min-h-11" onPress={() => void copy()} variant="outline">
        <Copy aria-hidden="true" className="size-4" /> {label}
      </Button>
      <span role="status" className="text-sm text-foreground/80">{feedback}</span>
    </div>
  );
}

function ClientSetupExamples({ secret }: { secret?: string }) {
  const headingId = useId();
  const key = secret ?? exampleKey;
  const origin = window.location.origin;
  const examples = [
    {
      title: 'Claude Code / Anthropic SDK',
      code: `export ANTHROPIC_BASE_URL="${origin}"\nexport ANTHROPIC_AUTH_TOKEN="${key}"`,
    },
    {
      title: 'OpenAI Codex CLI (Responses API)',
      code: `model_provider = "gateway"\n\n[model_providers.gateway]\nname = "AI Relay Gateway"\nbase_url = "${origin}/v1"\nenv_key = "GATEWAY_KEY"\nwire_api = "responses"\n\n# export GATEWAY_KEY="${key}"`,
    },
    {
      title: 'OpenAI SDK / OpenCode',
      code: `export OPENAI_BASE_URL="${origin}/v1"\nexport OPENAI_API_KEY="${key}"`,
    },
  ];

  return (
    <section aria-labelledby={headingId} className="min-w-0 space-y-3">
      <div>
        <h2 id={headingId} className="font-semibold">Client setup examples</h2>
        {!secret ? <p className="mt-1 text-sm text-foreground/80">Replace the example key with your gateway key.</p> : null}
      </div>
      <div className={secret ? 'space-y-3' : 'grid gap-3 lg:grid-cols-3'}>
        {examples.map(({ title, code }) => (
          <div key={title} className="min-w-0 space-y-2 rounded-lg bg-surface-secondary p-3">
            <h3 className="text-sm font-medium">{title}</h3>
            <pre className="min-w-0 whitespace-pre-wrap wrap-anywhere text-xs"><code>{code}</code></pre>
            <CopyValue label="Copy example" accessibleLabel={'Copy example for ' + title} value={code} />
          </div>
        ))}
      </div>
    </section>
  );
}
