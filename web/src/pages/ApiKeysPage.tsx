import { useCallback, useEffect, useId, useRef, useState } from 'react';
import type { FormEvent } from 'react';
import { Button, Chip } from '@heroui/react';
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
import { api, type KeyStatus, type ProviderDTO, type ProviderKeyDTO } from '@/lib/api';
import { fmtMs, fmtRelative } from '@/lib/format';

const STATUS: Record<KeyStatus, { label: string; color: 'success' | 'warning' | 'danger' | 'default' }> = {
  active: { label: 'Active', color: 'success' },
  rate_limited: { label: 'Rate limited', color: 'warning' },
  exhausted: { label: 'Exhausted', color: 'warning' },
  invalid: { label: 'Invalid', color: 'danger' },
  disabled: { label: 'Disabled', color: 'default' },
};

const STATUS_OPTIONS = [
  { value: 'all', label: 'All statuses' },
  ...Object.entries(STATUS).map(([value, { label }]) => ({ value, label })),
];

interface Collection<Row> {
  rows: Row[];
  loaded: boolean;
  state: 'loading' | 'ready' | 'stale' | 'error';
  error?: string;
}

interface KeyDraft {
  alias: string;
  priority: string;
  weight: string;
  maxConcurrency: string;
}

interface AddDraft {
  providerId: string;
  rawKeys: string;
  aliasPrefix: string;
  weight: string;
  maxConcurrency: string;
}

const DIAGNOSTICS = { test: 'Test', balance: 'Check balance', recheck: 'Recheck' } as const;
type DiagnosticAction = keyof typeof DIAGNOSTICS;
type KeyAction = DiagnosticAction | 'edit' | 'status' | 'delete';

interface Diagnostic {
  operation: DiagnosticAction;
  state: 'pending' | 'success' | 'warning' | 'error';
  message: string;
}

function keyName(key: ProviderKeyDTO) {
  return key.alias || key.key_hint;
}

function emptyDraft(providerId = ''): AddDraft {
  return { providerId, rawKeys: '', aliasPrefix: '', weight: '1', maxConcurrency: '' };
}

function concurrency(draft: string) {
  return draft.trim() === '' ? null : Number(draft);
}

export function ApiKeysPage() {
  const [keys, setKeys] = useState<Collection<ProviderKeyDTO>>({ rows: [], loaded: false, state: 'loading' });
  const [providers, setProviders] = useState<Collection<ProviderDTO>>({ rows: [], loaded: false, state: 'loading' });
  const [filterProvider, setFilterProvider] = useState('all');
  const [filterStatus, setFilterStatus] = useState('all');
  const [addDraft, setAddDraft] = useState<AddDraft | null>(null);
  const [editing, setEditing] = useState<{ key: ProviderKeyDTO; draft: KeyDraft } | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<ProviderKeyDTO | null>(null);
  const [addPending, setAddPending] = useState(false);
  const [formError, setFormError] = useState('');
  const [deleteError, setDeleteError] = useState('');
  const [notice, setNotice] = useState('');
  const [pending, setPending] = useState<Partial<Record<number, KeyAction>>>({});
  const [diagnostics, setDiagnostics] = useState<Partial<Record<number, Diagnostic>>>({});
  const [rowErrors, setRowErrors] = useState<Partial<Record<number, string>>>({});
  const formId = useId();
  const keyRequest = useRef<AbortController | null>(null);
  const providerRequest = useRef<AbortController | null>(null);
  const addOperation = useRef<symbol | null>(null);
  const rowOperations = useRef(new Map<number, AbortController>());
  const lifetime = useRef(0);
  const addButton = useRef<HTMLButtonElement>(null);
  const refreshButton = useRef<HTMLButtonElement>(null);
  const opener = useRef<HTMLButtonElement | null>(null);
  const menuButtons = useRef(new Map<number, HTMLButtonElement>());

  const loadKeys = useCallback(async () => {
    keyRequest.current?.abort();
    const request = new AbortController();
    keyRequest.current = request;
    setKeys((current) => ({ ...current, state: 'loading' }));
    try {
      const { keys: rows } = await api.get<{ keys: ProviderKeyDTO[] }>('/keys', { signal: request.signal });
      if (request.signal.aborted) return;
      setKeys({ rows, loaded: true, state: 'ready' });
      return rows;
    } catch (error) {
      if (request.signal.aborted) return;
      setKeys((current) => ({
        ...current,
        state: current.loaded ? 'stale' : 'error',
        error: (error as Error).message,
      }));
    }
  }, []);

  const loadProviders = useCallback(async () => {
    providerRequest.current?.abort();
    const request = new AbortController();
    providerRequest.current = request;
    setProviders((current) => ({ ...current, state: 'loading' }));
    try {
      const { providers: rows } = await api.get<{ providers: ProviderDTO[] }>('/providers', { signal: request.signal });
      if (!request.signal.aborted) setProviders({ rows, loaded: true, state: 'ready' });
    } catch (error) {
      if (request.signal.aborted) return;
      setProviders((current) => ({
        ...current,
        state: current.loaded ? 'stale' : 'error',
        error: (error as Error).message,
      }));
    }
  }, []);

  useEffect(() => {
    void loadKeys();
    void loadProviders();
    return () => {
      lifetime.current += 1;
      keyRequest.current?.abort();
      providerRequest.current?.abort();
      for (const operation of rowOperations.current.values()) operation.abort();
      rowOperations.current.clear();
    };
  }, [loadKeys, loadProviders]);

  const providerOptions = providers.rows.map((provider) => ({
    value: String(provider.id), label: provider.name,
  }));
  const filtered = keys.rows.filter((key) =>
    (filterProvider === 'all' || String(key.provider_id) === filterProvider) &&
    (filterStatus === 'all' || key.status === filterStatus));

  const restoreFocus = () => {
    const previousOpener = opener.current;
    requestAnimationFrame(() => {
      if (previousOpener?.isConnected) previousOpener.focus();
      else if (addButton.current && !addButton.current.disabled) addButton.current.focus();
      else refreshButton.current?.focus();
    });
  };

  const closeForm = () => {
    setAddDraft(null);
    setEditing(null);
    restoreFocus();
  };

  const closeDelete = () => {
    setDeleteTarget(null);
    restoreFocus();
  };

  const openAdd = () => {
    if (!providerOptions.length || addOperation.current) return;
    opener.current = addButton.current;
    setFormError('');
    setAddDraft(emptyDraft(providerOptions[0].value));
  };

  const openEdit = (key: ProviderKeyDTO) => {
    if (rowOperations.current.has(key.id)) return;
    opener.current = menuButtons.current.get(key.id) ?? null;
    setFormError('');
    setEditing({
      key,
      draft: {
        alias: key.alias,
        priority: String(key.priority),
        weight: String(key.weight),
        maxConcurrency: key.max_concurrency === null ? '' : String(key.max_concurrency),
      },
    });
  };

  const openDelete = (key: ProviderKeyDTO) => {
    if (rowOperations.current.has(key.id)) return;
    opener.current = menuButtons.current.get(key.id) ?? null;
    setDeleteError('');
    setDeleteTarget(key);
  };

  const addKeys = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (addOperation.current || !addDraft?.providerId) return;
    const submitted = addDraft.rawKeys.split(/[\r\n,]+/).map((value) => value.trim()).filter(Boolean);
    if (!submitted.length) {
      setFormError('Enter at least one API key.');
      event.currentTarget.querySelector('textarea')?.focus();
      return;
    }

    const token = Symbol();
    const generation = lifetime.current;
    addOperation.current = token;
    setAddPending(true);
    setFormError('');
    setNotice('');
    try {
      const { added, duplicates } = await api.post<{ added: number; duplicates: number }>(
        '/providers/' + addDraft.providerId + '/keys',
        {
          keys: addDraft.rawKeys,
          alias_prefix: addDraft.aliasPrefix || undefined,
          weight: Number(addDraft.weight) || 1,
          max_concurrency: concurrency(addDraft.maxConcurrency),
        },
      );
      if (generation !== lifetime.current || addOperation.current !== token) return;
      setNotice('Keys added: ' + added + '. Duplicates skipped: ' + duplicates + '.');
      closeForm();
      await loadKeys();
    } catch (error) {
      if (generation === lifetime.current && addOperation.current === token) {
        let message = (error as Error).message;
        for (const secret of submitted) message = message.replaceAll(secret, '[redacted]');
        setFormError(message);
      }
    } finally {
      if (generation === lifetime.current && addOperation.current === token) {
        addOperation.current = null;
        setAddPending(false);
      }
    }
  };

  const runKeyOperation = async (
    key: ProviderKeyDTO,
    action: KeyAction,
    work: (signal: AbortSignal) => Promise<void>,
  ) => {
    const id = key.id;
    if (rowOperations.current.has(id)) return;
    const operation = new AbortController();
    rowOperations.current.set(id, operation);
    setPending((current) => ({ ...current, [id]: action }));
    setRowErrors((current) => ({ ...current, [id]: undefined }));
    try {
      await work(operation.signal);
    } finally {
      if (rowOperations.current.get(id) === operation) {
        rowOperations.current.delete(id);
        setPending((current) => ({ ...current, [id]: undefined }));
      }
    }
  };

  const saveEdit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!editing) return;
    const { key, draft } = editing;
    const cap = concurrency(draft.maxConcurrency);
    setFormError('');
    setNotice('');
    void runKeyOperation(key, 'edit', async (signal) => {
      try {
        await api.put<{ ok: boolean }>('/keys/' + key.id, {
          alias: draft.alias,
          priority: Number(draft.priority) || 0,
          weight: Number(draft.weight) || 1,
          max_concurrency: cap,
        });
        if (signal.aborted) return;
        const saved = (await loadKeys())?.find((row) => row.id === key.id);
        if (signal.aborted) return;
        if (cap === null && saved?.max_concurrency != null) {
          setNotice('Settings saved. The gateway retained the concurrency cap of ' + saved.max_concurrency + '.');
        } else if (saved) {
          setNotice('API key settings saved.');
        } else {
          setNotice('The gateway accepted the change. Refresh the list to verify the saved settings.');
        }
        closeForm();
      } catch (error) {
        if (!signal.aborted) setFormError((error as Error).message);
      }
    });
  };

  const updateStatus = (key: ProviderKeyDTO) => {
    const status = key.status === 'active' ? 'disabled' : 'active';
    setNotice('');
    void runKeyOperation(key, 'status', async (signal) => {
      try {
        await api.put('/keys/' + key.id, { status });
        if (signal.aborted) return;
        const saved = (await loadKeys())?.find((row) => row.id === key.id);
        if (!signal.aborted) {
          setNotice(saved
            ? keyName(saved) + ' is ' + STATUS[saved.status].label.toLowerCase() + '.'
            : 'The gateway accepted the status change. Refresh the list to verify the saved status.');
        }
      } catch (error) {
        if (!signal.aborted) setRowErrors((current) => ({ ...current, [key.id]: (error as Error).message }));
      }
    });
  };

  const runDiagnostic = (key: ProviderKeyDTO, action: DiagnosticAction) => {
    void runKeyOperation(key, action, async (signal) => {
      const update = (state: Diagnostic['state'], message: string) => {
        if (!signal.aborted) setDiagnostics((current) => ({ ...current, [key.id]: { operation: action, state, message } }));
      };

      update('pending', 'Working…');
      const path = '/keys/' + key.id;
      const options = { signal };
      try {
        if (action === 'test') {
          const result = await api.post<{ ok: boolean; ms: number; message: string; status?: number }>(path + '/test', undefined, options);
          const status = result.status ? 'HTTP ' + result.status + ' · ' : '';
          update(result.ok ? 'success' : 'error', status + result.message + ' · ' + fmtMs(result.ms));
        } else if (action === 'balance') {
          const result = await api.post<{ supported: boolean; balance: number | null; error?: string }>(path + '/check-balance', undefined, options);
          if (result.error) update(result.supported ? 'error' : 'warning', (result.supported ? '' : 'Unsupported. ') + result.error);
          else if (!result.supported) update('warning', 'Balance endpoint not supported.');
          else if (result.balance === null) update('warning', 'No balance returned.');
          else update('success', '$' + result.balance.toFixed(4));
        } else {
          const result = await api.post<{ result: string; detail: string }>(path + '/recheck', undefined, options);
          update(result.result === 'reactivated' ? 'success' : 'warning', result.result + ' · ' + result.detail);
        }
        if (!signal.aborted) await loadKeys();
      } catch (error) {
        update('error', 'Request failed. ' + (error as Error).message);
      }
    });
  };

  const deleteKey = async (key: ProviderKeyDTO) => {
    await runKeyOperation(key, 'delete', async (signal) => {
      try {
        await api.del('/keys/' + key.id);
        if (signal.aborted) return;
        setKeys((current) => ({ ...current, rows: current.rows.filter((row) => row.id !== key.id) }));
        setDiagnostics((current) => {
          const next = { ...current };
          delete next[key.id];
          return next;
        });
        setNotice('Deleted API key ' + keyName(key) + '.');
        await loadKeys();
      } catch (error) {
        if (signal.aborted) return;
        setDeleteError((error as Error).message);
        throw error;
      }
    });
  };

  const columns: ConsoleTableColumn<ProviderKeyDTO>[] = [
    {
      key: 'key', label: 'Provider / Key hint', isRowHeader: true, render: (key) => (
        <div className="w-44 space-y-1 wrap-anywhere">
          <p className="font-semibold">{key.provider_name ?? '#' + key.provider_id}</p>
          {key.alias ? <p>{key.alias}</p> : null}
          <p className="font-mono text-sm text-muted">{key.key_hint}</p>
        </div>
      ),
    },
    {
      key: 'status', label: 'Status', render: (key) => (
        <div className="min-w-24 space-y-1">
          <Chip color={STATUS[key.status].color} variant="soft">{STATUS[key.status].label}</Chip>
          <p className="text-sm text-muted tabular-nums">In flight: {key.in_flight ?? 0}</p>
        </div>
      ),
    },
    {
      key: 'limits', label: 'Priority / Weight / Concurrency', render: (key) => (
        <div className="min-w-36 text-sm tabular-nums">
          <p>Priority: {key.priority}</p>
          <p>Weight: {key.weight}</p>
          <p>Concurrency: {key.max_concurrency === null ? 'Inherit' : key.max_concurrency === 0 ? '0 (uncapped)' : key.max_concurrency}</p>
        </div>
      ),
    },
    {
      key: 'balance', label: 'Balance', render: (key) => (
        <div className="min-w-20 text-sm tabular-nums">
          <p>{key.balance !== null ? '$' + key.balance.toFixed(3) : 'Unavailable'}</p>
          {key.balance_checked_at ? <p className="text-muted">{fmtRelative(key.balance_checked_at)}</p> : null}
        </div>
      ),
    },
    {
      key: 'details', label: 'Details', render: (key) => {
        const diagnostic = diagnostics[key.id];
        return (
          <div className="w-64 space-y-1 wrap-anywhere text-sm">
            {key.status_code !== null ? <p>HTTP {key.status_code}</p> : null}
            {key.status_reason ? <p className="text-muted">{key.status_reason}</p> : null}
            {key.cooldown_until ? <p>Cooldown ends {fmtRelative(key.cooldown_until)}</p> : null}
            {key.next_recheck_at ? <p>Next recheck {fmtRelative(key.next_recheck_at)}</p> : null}
            <div aria-live="polite" className="space-y-1">
              {pending[key.id] === 'status' ? <p>Updating key status…</p> : null}
              {rowErrors[key.id] ? <p className="text-danger">Status update failed. {rowErrors[key.id]}</p> : null}
              {diagnostic ? (
                <div className="border-t border-separator pt-1">
                  <p className="font-semibold">{DIAGNOSTICS[diagnostic.operation]} · {keyName(key)}</p>
                  <p className={diagnostic.state === 'error' ? 'text-danger' : 'text-muted'}>{diagnostic.message}</p>
                </div>
              ) : null}
            </div>
          </div>
        );
      },
    },
    {
      key: 'actions', label: 'Actions', render: (key) => {
        const isPending = Boolean(pending[key.id]);
        const actions: ConsoleAction[] = [
          { id: 'balance', label: 'Check balance' },
          ...(key.status === 'exhausted' ? [{ id: 'recheck', label: 'Recheck exhausted' }] : []),
          { id: 'status', label: key.status === 'active' ? 'Disable' : 'Enable' },
          { id: 'edit', label: 'Edit' },
          { id: 'delete', label: 'Delete', variant: 'danger' },
        ];
        return (
          <div className="flex gap-2">
            <Button
              aria-label={'Test ' + keyName(key)}
              className="min-h-11"
              isDisabled={isPending}
              isPending={pending[key.id] === 'test'}
              onPress={() => runDiagnostic(key, 'test')}
              variant="outline"
            >
              Test
            </Button>
            <ConsoleActionsMenu
              accessibleLabel={'More actions for ' + keyName(key)}
              actions={actions}
              isDisabled={isPending}
              label="More"
              triggerRef={(element) => {
                if (element) menuButtons.current.set(key.id, element);
                else menuButtons.current.delete(key.id);
              }}
              onAction={(action) => {
                if (action === 'balance' || action === 'recheck') runDiagnostic(key, action);
                else if (action === 'status') updateStatus(key);
                else if (action === 'edit') openEdit(key);
                else if (action === 'delete') openDelete(key);
              }}
            />
          </div>
        );
      },
    },
  ];

  return (
    <div className="space-y-4">
      <ConsolePageHeader
        title="API Keys"
        description="Manage encrypted upstream keys, limits, balances, and recovery."
      />
      <div className="flex flex-wrap items-end gap-2">
        <div className="w-full min-w-0 sm:w-56">
          <ConsoleSelect label="Filter by provider" options={[{ value: 'all', label: 'All providers' }, ...providerOptions]} value={filterProvider} onChange={setFilterProvider} />
        </div>
        <div className="w-full min-w-0 sm:w-48">
          <ConsoleSelect label="Filter by status" options={STATUS_OPTIONS} value={filterStatus} onChange={setFilterStatus} />
        </div>
        <Button className="min-h-11" ref={refreshButton} onPress={() => { void loadKeys(); void loadProviders(); }} variant="outline">
          Refresh
        </Button>
        <Button className="min-h-11 [--button-fg:var(--eclipse)]" ref={addButton} isDisabled={!providerOptions.length} onPress={openAdd}>Add Keys</Button>
      </div>
      {!providerOptions.length && providers.state === 'ready' ? <p className="text-sm text-foreground">Add a provider before adding API keys.</p> : null}
      {providers.state === 'error' || providers.state === 'stale' ? (
        <ConsoleFeedback
          state={providers.loaded ? 'partial' : 'error'}
          title="Couldn't load providers."
          description={providers.error}
          onRetry={() => void loadProviders()}
          retryLabel="Retry providers"
        />
      ) : null}
      {notice ? <p className="wrap-anywhere text-sm" role="status">{notice}</p> : null}
      <ConsoleDataRegion
        label="API keys"
        state={keys.state}
        columns={columns}
        rows={filtered}
        rowKey={(key) => key.id}
        emptyState={keys.rows.length
          ? { kind: 'filtered-empty', title: 'No API keys match the current filter', description: 'Change or clear the filters, or add keys to a provider.' }
          : { kind: 'empty', title: 'No API keys yet', description: 'Add keys to a provider to authenticate upstream requests.' }}
        statusMessage={keys.state === 'error'
          ? "Couldn't load API keys. Check that the gateway is running, then retry. " + (keys.error ?? '')
          : keys.state === 'stale' ? 'Refresh failed. Showing the last successful results. ' + (keys.error ?? '') : undefined}
        onRetry={() => void loadKeys()}
      />
      <ConsoleModal
        open={Boolean(addDraft)}
        onOpenChange={(open) => { if (!open && !addOperation.current) closeForm(); }}
        dismissable={!addPending}
        title="Add API keys"
        footer={<ConsoleFormActions form={formId + '-add'} submitLabel="Encrypt & Add Keys" pendingLabel="Encrypting keys…"
          isPending={addPending} onCancel={closeForm} />}
      >
        {addDraft ? (
          <ConsoleForm id={formId + '-add'} onSubmit={(event) => void addKeys(event)} isPending={addPending}>
            {formError ? <ConsoleFeedback state="error" title="Couldn't add API keys. Your edits are still available." description={formError} /> : null}
            <ConsoleSelect label="Provider" options={providerOptions} value={addDraft.providerId} onChange={(providerId) => setAddDraft({ ...addDraft, providerId })} />
            <ConsoleTextarea label="API keys" description="Use one key per line or separate keys with commas." isRequired value={addDraft.rawKeys} onChange={(rawKeys) => setAddDraft({ ...addDraft, rawKeys })} />
            <ConsoleTextField label="Alias prefix (optional)" value={addDraft.aliasPrefix} onChange={(aliasPrefix) => setAddDraft({ ...addDraft, aliasPrefix })} />
            <div className="grid gap-4 sm:grid-cols-2">
              <ConsoleTextField label="Weight" type="number" min={1} value={addDraft.weight} onChange={(weight) => setAddDraft({ ...addDraft, weight })} />
              <ConsoleTextField label="Max concurrency" description="Leave blank to inherit. Use 0 for uncapped." type="number" min={0} value={addDraft.maxConcurrency} onChange={(maxConcurrency) => setAddDraft({ ...addDraft, maxConcurrency })} />
            </div>
          </ConsoleForm>
        ) : null}
      </ConsoleModal>
      <ConsoleModal
        open={Boolean(editing)}
        onOpenChange={(open) => { if (!open && (!editing || !rowOperations.current.has(editing.key.id))) closeForm(); }}
        dismissable={!editing || pending[editing.key.id] !== 'edit'}
        title="Edit API key"
        footer={<ConsoleFormActions form={formId + '-edit'} submitLabel="Save changes"
          isPending={!!editing && pending[editing.key.id] === 'edit'} onCancel={closeForm} />}
      >
        {editing ? (
          <ConsoleForm id={formId + '-edit'} onSubmit={saveEdit} isPending={pending[editing.key.id] === 'edit'}>
            {formError ? <ConsoleFeedback state="error" title="Couldn't save API key. Your edits are still available." description={formError} /> : null}
            <ConsoleTextField label="Alias" value={editing.draft.alias} onChange={(alias) => setEditing({ ...editing, draft: { ...editing.draft, alias } })} />
            <div className="grid gap-4 sm:grid-cols-3">
              <ConsoleTextField label="Priority" type="number" value={editing.draft.priority} onChange={(priority) => setEditing({ ...editing, draft: { ...editing.draft, priority } })} />
              <ConsoleTextField label="Weight" type="number" min={1} value={editing.draft.weight} onChange={(weight) => setEditing({ ...editing, draft: { ...editing.draft, weight } })} />
              <ConsoleTextField label="Max concurrency" description="Leave blank to inherit. Use 0 for uncapped." type="number" min={0} value={editing.draft.maxConcurrency} onChange={(maxConcurrency) => setEditing({ ...editing, draft: { ...editing.draft, maxConcurrency } })} />
            </div>
          </ConsoleForm>
        ) : null}
      </ConsoleModal>
      <ConsoleConfirmDialog
        open={Boolean(deleteTarget)}
        onOpenChange={(open) => { if (!open) closeDelete(); }}
        title="Delete API key?"
        description={deleteTarget ? 'Delete API key "' + keyName(deleteTarget) + '"? This cannot be undone.' : ''}
        target=""
        effect=""
        confirmLabel="Delete API key"
        cancelLabel="Keep key"
        errorMessage={deleteError}
        onConfirm={async () => { if (deleteTarget) await deleteKey(deleteTarget); }}
      />
    </div>
  );
}
