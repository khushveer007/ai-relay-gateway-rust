import { useCallback, useEffect, useId, useRef, useState, type FormEvent } from 'react';
import { Button, Chip, Form, Tooltip } from '@heroui/react';
import { ArrowDown, ArrowUp, Plus, Trash2 } from 'lucide-react';
import { api, type ProviderDTO, type RouteDTO } from '@/lib/api';
import {
  ConsoleConfirmDialog,
  ConsoleFeedback,
  ConsoleModal,
  ConsolePageHeader,
  ConsoleTextField,
  ConsoleTextarea,
} from '@/components/console-ui';

interface RouteDraft {
  name: string;
  patternText: string;
  position: string;
  providerIds: number[];
}

const emptyDraft: RouteDraft = { name: '', patternText: '', position: '10', providerIds: [] };

function ProviderStatus({ provider }: { provider: ProviderDTO | undefined }) {
  return (
    <Chip className="[--chip-fg:var(--foreground)]" size="sm" variant="soft" color={provider?.enabled ? 'success' : 'default'}>
      {provider ? (provider.enabled ? 'Enabled' : 'Disabled') : 'Status unavailable'}
    </Chip>
  );
}

export function RoutesPage() {
  const [routes, setRoutes] = useState<RouteDTO[]>([]);
  const [providers, setProviders] = useState<ProviderDTO[]>([]);
  const [loading, setLoading] = useState(true);
  const [providersLoading, setProvidersLoading] = useState(true);
  const [routesLoaded, setRoutesLoaded] = useState(false);
  const [loadError, setLoadError] = useState('');
  const [providerError, setProviderError] = useState('');
  const [modalOpen, setModalOpen] = useState(false);
  const [editing, setEditing] = useState<RouteDTO | null>(null);
  const [draft, setDraft] = useState(emptyDraft);
  const [pending, setPending] = useState<'save' | 'delete' | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<RouteDTO | null>(null);
  const [deleteError, setDeleteError] = useState('');
  const [formError, setFormError] = useState('');
  const [notice, setNotice] = useState('');
  const formId = useId();
  const readRequests = useRef<Partial<Record<'routes' | 'providers', AbortController>>>({});
  const writeRequest = useRef<AbortController | null>(null);
  const addButton = useRef<HTMLButtonElement>(null);
  const opener = useRef<HTMLElement | null>(null);
  const saving = pending === 'save';

  const load = useCallback(async (scope: 'routes' | 'providers') => {
    readRequests.current[scope]?.abort();
    const request = new AbortController();
    readRequests.current[scope] = request;
    const isRoutes = scope === 'routes';
    const setLoadingState = isRoutes ? setLoading : setProvidersLoading;
    const setError = isRoutes ? setLoadError : setProviderError;
    setLoadingState(true);
    setError('');
    try {
      const options = { signal: request.signal };
      if (isRoutes) {
        const { routes } = await api.get<{ routes: RouteDTO[] }>('/routes', options);
        if (request.signal.aborted) return;
        setRoutes(routes);
        setRoutesLoaded(true);
      } else {
        const { providers } = await api.get<{ providers: ProviderDTO[] }>('/providers', options);
        if (!request.signal.aborted) setProviders(providers);
      }
    } catch (error) {
      if (!request.signal.aborted) setError((error as Error).message);
    } finally {
      if (!request.signal.aborted) setLoadingState(false);
    }
  }, []);

  useEffect(() => {
    void load('routes');
    void load('providers');
    return () => {
      Object.values(readRequests.current).forEach((request) => request.abort());
      writeRequest.current?.abort();
    };
  }, [load]);

  const providerMap = new Map(providers.map((provider) => [provider.id, provider]));
  const providerName = (id: number) => providerMap.get(id)?.name ?? 'Provider #' + id;
  const focusOpener = () => requestAnimationFrame(() => {
    (opener.current?.isConnected ? opener.current : addButton.current)?.focus();
  });

  const openForm = (route: RouteDTO | null, target: Element) => {
    if (writeRequest.current) return;
    opener.current = target instanceof HTMLElement ? target : null;
    setEditing(route);
    setDraft(route ? {
      name: route.name,
      patternText: route.model_patterns.join('\n'),
      position: String(route.position),
      providerIds: route.provider_ids,
    } : emptyDraft);
    setFormError('');
    setModalOpen(true);
  };

  const closeForm = () => {
    setModalOpen(false);
    focusOpener();
  };

  const openDelete = (route: RouteDTO, target: Element) => {
    if (writeRequest.current) return;
    opener.current = target instanceof HTMLElement ? target : null;
    setDeleteError('');
    setDeleteTarget(route);
  };

  const closeDelete = () => {
    setDeleteTarget(null);
    focusOpener();
  };

  const setDraftField = <Field extends keyof RouteDraft>(field: Field, value: RouteDraft[Field]) => {
    setDraft((current) => ({ ...current, [field]: value }));
  };

  const moveProvider = (id: number, offset: number) => {
    setDraft((current) => {
      const index = current.providerIds.indexOf(id);
      const target = index + offset;
      if (index < 0 || target < 0 || target >= current.providerIds.length) return current;
      const providerIds = [...current.providerIds];
      [providerIds[index], providerIds[target]] = [providerIds[target], providerIds[index]];
      return { ...current, providerIds };
    });
    const target = draft.providerIds.indexOf(id) + offset;
    if ((target === 0 && offset < 0) || (target === draft.providerIds.length - 1 && offset > 0)) {
      const direction = offset < 0 ? 'down' : 'up';
      requestAnimationFrame(() => document.getElementById(`${formId}-${direction}-${id}`)?.focus());
    }
  };

  const editProviderSelection = (id: number, selected: boolean) => {
    setDraft((current) => {
      if (!selected) return { ...current, providerIds: current.providerIds.filter((value) => value !== id) };
      if (current.providerIds.includes(id)) return current;
      return { ...current, providerIds: [...current.providerIds, id] };
    });
    const action = selected ? 'remove' : 'add';
    requestAnimationFrame(() => {
      (document.getElementById(`${formId}-${action}-${id}`) ?? document.getElementById(formId + '-chain'))?.focus();
    });
  };

  const saveRoute = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (writeRequest.current) return;
    const request = new AbortController();
    writeRequest.current = request;
    setFormError('');
    setPending('save');
    const payload = {
      name: draft.name,
      model_patterns: editing && (editing.is_default || draft.patternText === editing.model_patterns.join('\n'))
        ? editing.model_patterns
        : draft.patternText.split(/[\n,]/).map((pattern) => pattern.trim()).filter(Boolean),
      position: Number(draft.position) || 0,
      provider_ids: draft.providerIds,
    };
    try {
      const options = { signal: request.signal };
      if (editing) await api.put('/routes/' + editing.id, payload, options);
      else await api.post('/routes', payload, options);
      if (request.signal.aborted) return;
      setNotice(editing ? 'Route saved.' : 'Route created.');
      await load('routes');
      if (request.signal.aborted) return;
      closeForm();
    } catch (error) {
      if (!request.signal.aborted) setFormError((error as Error).message);
    } finally {
      if (!request.signal.aborted) {
        writeRequest.current = null;
        setPending(null);
      }
    }
  };

  const deleteRoute = async () => {
    if (!deleteTarget || deleteTarget.is_default || writeRequest.current) return;
    const request = new AbortController();
    writeRequest.current = request;
    setDeleteError('');
    setPending('delete');
    try {
      await api.del('/routes/' + deleteTarget.id, { signal: request.signal });
      if (request.signal.aborted) return;
      setRoutes((current) => current.filter((route) => route.id !== deleteTarget.id));
      opener.current = addButton.current;
      setNotice('Route deleted.');
      await load('routes');
    } catch (error) {
      if (request.signal.aborted) return;
      setDeleteError((error as Error).message);
      throw error;
    } finally {
      if (!request.signal.aborted) {
        writeRequest.current = null;
        setPending(null);
      }
    }
  };

  const providerFeedback = providersLoading
    ? <ConsoleFeedback state="loading" title="Loading provider choices…" />
    : providerError
      ? <ConsoleFeedback state="partial" title="Provider data is unavailable. Showing any previously loaded provider details." description={providerError} retryLabel="Retry providers" onRetry={() => void load('providers')} />
      : null;

  return (
    <div className="min-w-0">
      <ConsolePageHeader
        title="Routing & Failover Chains"
        description="Routing precedence starts with the gateway key binding, then uses the first matching model pattern by position, then the default route."
        actions={
          <Button ref={addButton} isDisabled={pending !== null} className="min-h-11 [--button-fg:var(--eclipse)]" onPress={(event) => openForm(null, event.target)}>
            <Plus aria-hidden="true" className="size-4" /> Add Route
          </Button>
        }
      />
      {notice ? <p className="mb-3 text-sm" role="status">{notice}</p> : null}
      {loading ? <ConsoleFeedback state="loading" title="Loading routes…" /> : null}
      {loadError ? (
        <ConsoleFeedback
          state={routesLoaded ? 'stale' : 'error'}
          title={routesLoaded ? 'Route refresh failed. Showing the last successful results.' : "Couldn't load routes. Check that the gateway is running, then retry."}
          description={loadError}
          retryLabel="Retry routes"
          onRetry={() => void load('routes')}
        />
      ) : null}
      {providerFeedback}
      {!loading && !loadError && routes.length === 0 ? (
        <div className="border-t border-separator py-5">
          <h2 className="font-semibold">No routes configured</h2>
          <p className="mt-1 text-sm text-foreground/80">Add a route to define model matching and provider failover.</p>
        </div>
      ) : null}
      {routes.map((route) => (
        <section key={route.id} aria-labelledby={formId + '-route-' + route.id} className="border-t border-separator py-4">
          <div className="flex flex-wrap items-start justify-between gap-2">
            <div className="min-w-0">
              <h2 id={formId + '-route-' + route.id} className="wrap-anywhere text-base font-semibold">{route.name}</h2>
              <div className="mt-1 flex flex-wrap items-center gap-2 text-sm text-foreground/80">
                {route.is_default ? <Chip size="sm" variant="soft">Default</Chip> : null}
                <span>Position {route.position}</span>
              </div>
            </div>
            <div className="flex flex-wrap gap-2">
              <Button aria-label={'Edit ' + route.name} className="min-h-11" isDisabled={pending !== null} onPress={(event) => openForm(route, event.target)} variant="outline">Edit</Button>
              {!route.is_default ? (
                <Button aria-label={'Delete ' + route.name} className="min-h-11" isDisabled={pending !== null} onPress={(event) => openDelete(route, event.target)} variant="danger-soft">Delete</Button>
              ) : null}
            </div>
          </div>
          <div className="mt-3 flex flex-wrap items-center gap-2 text-sm">
            <strong className="font-medium">Model patterns</strong>
            {route.is_default ? 'Catch-all fallback' : route.model_patterns.length === 0 ? 'Explicit key binding only' : (
              route.model_patterns.map((pattern, index) => (
                <code key={index} className="rounded bg-surface-secondary px-2 py-1 font-mono wrap-anywhere">{pattern}</code>
              ))
            )}
          </div>
          <h3 className="mt-3 text-sm font-medium">Failover chain</h3>
          {route.provider_ids.length === 0 ? <p className="mt-1 text-sm text-foreground/80">No providers attached</p> : (
            <ol className="mt-1 space-y-1 text-sm">
              {route.provider_ids.map((id, index) => (
                <li className="flex flex-wrap items-center gap-x-2 gap-y-1" key={id}>
                  <span className="tabular-nums">{index + 1}.</span>
                  <span className="min-w-0 wrap-anywhere">{providerName(id)}</span>
                  <ProviderStatus provider={providerMap.get(id)} />
                </li>
              ))}
            </ol>
          )}
        </section>
      ))}
      <ConsoleModal
        open={modalOpen}
        onOpenChange={(open) => { if (!open && !writeRequest.current) closeForm(); }}
        dismissable={!saving}
        title={editing ? 'Edit Route' : 'Create Route'}
        footer={
          <>
            <Button isDisabled={saving} onPress={closeForm} variant="tertiary">Cancel</Button>
            <Button className="min-h-11 [--button-fg:var(--eclipse)]" form={formId} isPending={saving} isDisabled={saving} type="submit">
              {saving ? 'Saving…' : editing ? 'Save Route' : 'Create Route'}
            </Button>
          </>
        }
      >
        <Form id={formId} aria-busy={saving} onSubmit={(event) => void saveRoute(event)}>
          <fieldset className="min-w-0 w-full space-y-4" disabled={saving}>
            {formError ? <ConsoleFeedback state="error" title="Couldn't save route. Your edits are still available." description={formError} /> : null}
            <div className="grid gap-4 sm:grid-cols-[2fr_1fr]">
              <ConsoleTextField label="Route name" isRequired value={draft.name} onChange={(value) => setDraftField('name', value)} />
              <ConsoleTextField label="Position" description="Lower position first." type="number" value={draft.position} onChange={(value) => setDraftField('position', value)} />
            </div>
            {editing?.is_default ? <p className="text-sm text-foreground/80">The default route is the catch-all fallback.</p> : (
              <ConsoleTextarea label="Model glob patterns" description="Separate patterns with new lines or commas. A route without patterns requires an explicit key binding." value={draft.patternText} onChange={(value) => setDraftField('patternText', value)} />
            )}
            <h3 id={formId + '-chain'} tabIndex={-1} className="text-sm font-medium">Ordered provider failover chain</h3>
            <p id={formId + '-chain-help'} className="text-sm text-foreground/80">The first provider can only move down, and the last can only move up.</p>
            {draft.providerIds.length === 0 ? <p className="text-sm text-foreground/80">No providers attached</p> : (
              <ol className="divide-y divide-separator border-y border-separator">
                {draft.providerIds.map((id, index) => (
                  <li key={id} className="flex flex-wrap items-center justify-between gap-2 py-2">
                    <div className="flex min-w-0 flex-wrap items-center gap-2">
                      <span className="min-w-0 wrap-anywhere text-sm">{index + 1}. {providerName(id)}</span>
                      <ProviderStatus provider={providerMap.get(id)} />
                    </div>
                    <div className="flex flex-wrap gap-1">
                      <Tooltip>
                        <Button id={`${formId}-up-${id}`} aria-describedby={formId + '-chain-help'} aria-label={'Move ' + providerName(id) + ' up'} className="min-h-11 min-w-11" isDisabled={saving || index === 0} isIconOnly onPress={() => moveProvider(id, -1)} variant="outline">
                          <ArrowUp aria-hidden="true" className="size-4" />
                        </Button>
                        <Tooltip.Content>Move up</Tooltip.Content>
                      </Tooltip>
                      <Tooltip>
                        <Button id={`${formId}-down-${id}`} aria-describedby={formId + '-chain-help'} aria-label={'Move ' + providerName(id) + ' down'} className="min-h-11 min-w-11" isDisabled={saving || index === draft.providerIds.length - 1} isIconOnly onPress={() => moveProvider(id, 1)} variant="outline">
                          <ArrowDown aria-hidden="true" className="size-4" />
                        </Button>
                        <Tooltip.Content>Move down</Tooltip.Content>
                      </Tooltip>
                      <Tooltip>
                        <Button id={`${formId}-remove-${id}`} aria-label={'Remove ' + providerName(id)} className="min-h-11 min-w-11" isDisabled={saving} isIconOnly onPress={() => editProviderSelection(id, false)} variant="danger-soft">
                          <Trash2 aria-hidden="true" className="size-4" />
                        </Button>
                        <Tooltip.Content>Remove provider</Tooltip.Content>
                      </Tooltip>
                    </div>
                  </li>
                ))}
              </ol>
            )}
            {providerFeedback}
            {!providersLoading && !providerError && providers.length === 0 ? (
              <p className="text-sm text-foreground/80">No providers configured. Add an upstream provider on the Providers page to attach it here.</p>
            ) : null}
            <div className="flex flex-wrap gap-2">
              {providers.filter((provider) => !draft.providerIds.includes(provider.id)).map((provider) => (
                <Button id={`${formId}-add-${provider.id}`} key={provider.id} aria-label={'Add ' + provider.name} className="h-auto min-h-11 max-w-full whitespace-normal wrap-anywhere" isDisabled={saving} onPress={() => editProviderSelection(provider.id, true)} variant="outline">
                  <Plus aria-hidden="true" className="size-4 shrink-0" /> <span className="min-w-0 wrap-anywhere">{provider.name}</span>
                </Button>
              ))}
            </div>
          </fieldset>
        </Form>
      </ConsoleModal>
      <ConsoleConfirmDialog
        open={Boolean(deleteTarget)}
        onOpenChange={(open) => { if (!open) closeDelete(); }}
        title="Delete route?"
        description={'Delete route "' + (deleteTarget?.name ?? '') + '"? This cannot be undone.'}
        target=""
        effect="Gateway keys bound to this route will use automatic routing."
        confirmLabel="Delete route"
        cancelLabel="Keep route"
        errorMessage={deleteError}
        isPending={pending === 'delete'}
        onConfirm={deleteRoute}
      />
    </div>
  );
}
