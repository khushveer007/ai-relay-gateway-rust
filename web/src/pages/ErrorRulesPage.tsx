import { Button, Checkbox, FieldError, Form, Input, Label, TextArea, TextField } from '@heroui/react';
import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react';
import { api, type ErrorAction, type ErrorRuleDTO, type ProviderDTO } from '@/lib/api';
import {
  ConsoleActionsMenu, ConsoleConfirmDialog, ConsoleDataRegion, ConsoleFeedback,
  ConsoleModal, ConsolePageHeader, ConsoleSelect, ConsoleTextField, type ConsoleTableColumn,
} from '@/components/console-ui';

const actions: ErrorAction[] = ['EXHAUSTED', 'INVALID_KEY', 'RATE_LIMITED', 'UPSTREAM_ERROR', 'CLIENT_ERROR'];
const actionOptions = actions.map((action) => ({ value: action, label: action }));
const globalScope = '0';

interface RuleDraft {
  provider: string;
  priority: string;
  status: string;
  regex: string;
  action: ErrorAction;
  cooldown: string;
  note: string;
  enabled: boolean;
}

interface RuleTestResult {
  action: ErrorAction;
  rule_id: number | null;
  cooldown_s: number | null;
  reason: string;
}

type RuleErrors = Partial<Record<'priority' | 'status' | 'regex' | 'cooldown', string>>;
type ReadKey = 'rules' | 'providers';
type ReadError = Partial<Record<ReadKey, string>>;

const defaultDraft: RuleDraft = {
  provider: globalScope,
  priority: '100',
  status: '',
  regex: '',
  action: 'RATE_LIMITED',
  cooldown: '60',
  note: '',
  enabled: true,
};

function validInteger(value: string, min: number, max: number) {
  return value.trim() !== '' && Number.isInteger(Number(value)) && Number(value) >= min && Number(value) <= max;
}

function validStatusRanges(value: string) {
  return value.split(/[,\s]+/u).filter(Boolean).every((segment) => {
    const parts = segment.split('-');
    return parts.length <= 2 && parts.every((part) => /^\d{3}$/.test(part) && validInteger(part, 100, 999)) &&
      (parts.length === 1 || Number(parts[0]) <= Number(parts[1]));
  });
}

function payloadForRule(rule: ErrorRuleDTO) {
  return {
    provider_id: rule.provider_id,
    priority: rule.priority,
    status_codes: rule.status_codes,
    body_regex: rule.body_regex,
    action: rule.action,
    cooldown_s: rule.action === 'RATE_LIMITED' ? rule.cooldown_s : null,
    note: rule.note,
    enabled: rule.enabled,
  };
}

export function ErrorRulesPage() {
  const [rules, setRules] = useState<ErrorRuleDTO[] | null>(null);
  const [providers, setProviders] = useState<ProviderDTO[] | null>(null);
  const [loading, setLoading] = useState<Record<ReadKey, boolean>>({ rules: true, providers: true });
  const [readErrors, setReadErrors] = useState<ReadError>({});
  const readRequests = useRef<Partial<Record<ReadKey, AbortController>>>({});

  const [draft, setDraft] = useState<RuleDraft | null>(null);
  const [editing, setEditing] = useState<ErrorRuleDTO | null>(null);
  const [fieldErrors, setFieldErrors] = useState<RuleErrors>({});
  const [deleteTarget, setDeleteTarget] = useState<ErrorRuleDTO | null>(null);
  const [pending, setPending] = useState<'save' | 'toggle' | 'delete' | null>(null);
  const [mutationError, setMutationError] = useState('');
  const [notice, setNotice] = useState('');
  const writeRequest = useRef<AbortController | null>(null);
  const createButton = useRef<HTMLButtonElement>(null);
  const opener = useRef<HTMLElement | null>(null);
  const editorForm = useRef<HTMLFormElement>(null);
  const focusAfterClose = useRef(false);
  const deferredFocusField = useRef<string | null>(null);

  const [testProvider, setTestProvider] = useState(globalScope);
  const [testStatus, setTestStatus] = useState('200');
  const [testRetryAfter, setTestRetryAfter] = useState('');
  const [testBody, setTestBody] = useState('{"error":{"message":"insufficient_quota"}}');
  const [testStatusError, setTestStatusError] = useState('');
  const [testError, setTestError] = useState('');
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<RuleTestResult | null>(null);
  const testRequest = useRef<AbortController | null>(null);

  const load = useCallback(async (key: ReadKey) => {
    readRequests.current[key]?.abort();
    const controller = new AbortController();
    readRequests.current[key] = controller;
    setLoading((prior) => ({ ...prior, [key]: true }));
    setReadErrors((prior) => ({ ...prior, [key]: undefined }));
    try {
      if (key === 'rules') {
        const response = await api.get<{ rules: ErrorRuleDTO[] }>('/rules', { signal: controller.signal });
        if (!controller.signal.aborted) setRules(response.rules);
      } else {
        const response = await api.get<{ providers: ProviderDTO[] }>('/providers', { signal: controller.signal });
        if (!controller.signal.aborted) setProviders(response.providers);
      }
    } catch (error) {
      if (!controller.signal.aborted) setReadErrors((prior) => ({ ...prior, [key]: (error as Error).message }));
    } finally {
      if (!controller.signal.aborted) setLoading((prior) => ({ ...prior, [key]: false }));
    }
  }, []);

  useEffect(() => {
    void load('rules');
    void load('providers');
    return () => {
      Object.values(readRequests.current).forEach((controller) => controller.abort());
      testRequest.current?.abort();
      writeRequest.current?.abort();
    };
  }, [load]);

  const providerOptions = (providers ?? []).map((provider) => ({ value: String(provider.id), label: provider.name }));
  const scopeName = (id: number | null) => id === null ? 'Global' :
    providerOptions.find((option) => option.value === String(id))?.label ?? 'Provider #' + id;
  const choicesFor = (id: string, label: string) => [
    { value: globalScope, label },
    ...providerOptions,
    ...(id !== globalScope && !providerOptions.some((option) => option.value === id)
      ? [{ value: id, label: 'Provider #' + id }] : []),
  ];

  useEffect(() => {
    if (!draft && !deleteTarget && !pending && focusAfterClose.current) {
      focusAfterClose.current = false;
      requestAnimationFrame(() => {
        (opener.current?.isConnected ? opener.current : createButton.current)?.focus();
      });
    }
    if (draft && !pending && deferredFocusField.current) {
      const field = editorForm.current?.elements.namedItem(deferredFocusField.current) as HTMLElement | null;
      deferredFocusField.current = null;
      field?.focus();
    }
  }, [draft, deleteTarget, pending]);

  function rememberTrigger(trigger: Element | null) {
    opener.current = trigger instanceof HTMLElement ? trigger : null;
  }

  function openEditor(rule: ErrorRuleDTO | null, trigger: Element | null) {
    if (writeRequest.current) return;
    rememberTrigger(trigger);
    setMutationError('');
    setFieldErrors({});
    setEditing(rule);
    setDraft(rule ? {
      provider: rule.provider_id === null ? globalScope : String(rule.provider_id),
      priority: String(rule.priority),
      status: rule.status_codes,
      regex: rule.body_regex ?? '',
      action: rule.action,
      cooldown: String(rule.cooldown_s ?? 60),
      note: rule.note ?? '',
      enabled: rule.enabled,
    } : defaultDraft);
  }

  function closeEditor() {
    focusAfterClose.current = true;
    setDraft(null);
    setMutationError('');
  }

  function setField<K extends keyof RuleDraft>(field: K, value: RuleDraft[K]) {
    setDraft((prior) => prior && { ...prior, [field]: value });
    setFieldErrors((prior) => ({ ...prior, [field]: undefined }));
  }

  async function changeRule(
    operation: NonNullable<typeof pending>,
    write: (signal: AbortSignal) => Promise<unknown>,
    success: string,
    onSuccess?: () => void,
  ) {
    if (writeRequest.current) return;
    const request = new AbortController();
    writeRequest.current = request;
    setPending(operation);
    setMutationError('');
    setNotice('');
    try {
      await write(request.signal);
      if (request.signal.aborted) return;
      onSuccess?.();
      setNotice(success);
      await load('rules');
    } catch (error) {
      if (request.signal.aborted) return;
      const message = (error as Error).message;
      setMutationError(message);
      if (operation === 'save') {
        const field = /regex/.test(message) ? 'regex' : /status_codes/.test(message) ? 'status' : 'priority';
        if (field !== 'priority') setFieldErrors((prior) => ({ ...prior, [field]: message }));
        deferredFocusField.current = field;
      }
      if (operation === 'delete') throw error;
    } finally {
      if (writeRequest.current === request) writeRequest.current = null;
      if (!request.signal.aborted) setPending(null);
    }
  }

  function saveRule(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!draft || writeRequest.current) return;
    const errors: RuleErrors = {};
    const regex = draft.regex.trim();
    const status = draft.status.split(/[,\s]+/u).filter(Boolean).join(',');
    if (!validInteger(draft.priority, 0, 100_000)) errors.priority = 'Enter a whole number from 0 to 100,000.';
    if (!validStatusRanges(status)) errors.status = 'Enter codes or inclusive ranges from 100 to 999.';
    else if (!status && !regex) errors.status = 'Enter a status filter, a body regex, or both.';
    if (new TextEncoder().encode(regex).length > 2000) errors.regex = 'Enter a body regex of up to 2,000 UTF-8 bytes.';
    if (draft.action === 'RATE_LIMITED' && !validInteger(draft.cooldown, 1, 604_800)) {
      errors.cooldown = 'Enter a whole number from 1 to 604,800 seconds.';
    }
    setFieldErrors(errors);
    const first = Object.keys(errors)[0];
    if (first) {
      (event.currentTarget.elements.namedItem(first) as HTMLElement | null)?.focus();
      return;
    }

    const payload = {
      provider_id: draft.provider === globalScope ? null : Number(draft.provider),
      priority: Number(draft.priority),
      status_codes: status,
      body_regex: regex || null,
      action: draft.action,
      cooldown_s: draft.action === 'RATE_LIMITED' ? Number(draft.cooldown) : null,
      note: draft.note.trim() || null,
      enabled: draft.enabled,
    };
    void changeRule('save', (signal) => editing
      ? api.put('/rules/' + editing.id, payload, { signal })
      : api.post('/rules', payload, { signal }),
      editing ? 'Error rule updated.' : 'Error rule created.', closeEditor);
  }

  async function classify(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (testRequest.current) return;
    if (!validInteger(testStatus, 100, 999)) {
      setTestStatusError('Enter a whole HTTP status from 100 to 999.');
      (event.currentTarget.elements.namedItem('test-status') as HTMLInputElement | null)?.focus();
      return;
    }

    const request = new AbortController();
    testRequest.current = request;
    setTesting(true);
    setTestError('');
    setTestResult(null);
    try {
      const result = await api.post<RuleTestResult>('/rules/test', {
        provider_id: Number(testProvider),
        status: Number(testStatus),
        body: testBody,
        retry_after: testRetryAfter.trim() || null,
      }, { signal: request.signal });
      if (!request.signal.aborted) setTestResult(result);
    } catch (error) {
      if (!request.signal.aborted) setTestError((error as Error).message);
    } finally {
      if (testRequest.current === request) testRequest.current = null;
      if (!request.signal.aborted) setTesting(false);
    }
  }

  function closeDelete() {
    focusAfterClose.current = true;
    setDeleteTarget(null);
    setMutationError('');
  }

  const columns: ConsoleTableColumn<ErrorRuleDTO>[] = [
    { key: 'scope', label: 'Scope and priority', isRowHeader: true, render: (rule) => (
      <div className="min-w-32 max-w-44 space-y-1">
        <p className="wrap-anywhere font-medium">{scopeName(rule.provider_id)}</p>
        <p className="font-mono text-xs tabular-nums">#{rule.id} · Priority {rule.priority}</p>
        <p className="text-xs text-foreground/80">{rule.origin === 'drop_list' ? 'Inherited' : 'Explicit'}</p>
      </div>
    ) },
    { key: 'status', label: 'HTTP status', render: (rule) => (
      <code className="block min-w-20 max-w-48 break-all text-xs">{rule.status_codes || 'Any'}</code>
    ) },
    { key: 'match', label: 'Body regex and note', render: (rule) => (
      <div className="min-w-40 max-w-64 space-y-1">
        {rule.body_regex ? <code className="block break-all text-xs">{rule.body_regex}</code> : <span className="text-foreground/80">Any body</span>}
        {rule.note ? <p className="wrap-anywhere text-xs text-foreground/80">{rule.note}</p> : null}
      </div>
    ) },
    { key: 'action', label: 'Classification', render: (rule) => (
      <div className="space-y-1">
        <code className="font-mono text-xs">{rule.action}</code>
        {rule.cooldown_s !== null ? <p className="text-xs">Cooldown {rule.cooldown_s}s</p> : null}
        <p className="text-xs text-foreground/80">{rule.enabled ? 'Enabled' : 'Disabled'}</p>
      </div>
    ) },
    { key: 'actions', label: 'Actions', render: (rule) => (
      rule.origin === 'drop_list' ? <span className="text-xs text-foreground/80">Managed in Provider</span> : (
        <div className="flex min-w-max items-center gap-2">
          <Button type="button" variant="outline" size="sm" className="min-h-11" aria-label={'Edit rule #' + rule.id}
            isDisabled={pending !== null || loading.rules || !!readErrors.rules}
            onPress={(event) => openEditor(rule, event.target)}>Edit</Button>
          <ConsoleActionsMenu label="More" accessibleLabel={'More actions for rule #' + rule.id}
            isDisabled={pending !== null || loading.rules || !!readErrors.rules}
            actions={[
              { id: 'toggle', label: rule.enabled ? 'Disable rule' : 'Enable rule' },
              { id: 'delete', label: 'Delete rule', variant: 'danger' },
            ]}
            onAction={(action) => {
              if (writeRequest.current) return;
              rememberTrigger(document.querySelector('[aria-label="More actions for rule #' + rule.id + '"]'));
              if (action === 'toggle') {
                focusAfterClose.current = true;
                void changeRule('toggle', (signal) => api.put('/rules/' + rule.id, {
                  ...payloadForRule(rule), enabled: !rule.enabled,
                }, { signal }), rule.enabled ? 'Error rule disabled.' : 'Error rule enabled.');
              } else if (action === 'delete') {
                setMutationError('');
                setDeleteTarget(rule);
              }
            }} />
        </div>
      )
    ) },
  ];

  return (
    <div className="min-w-0">
      <ConsolePageHeader title="Error Rules" description="Configure how gateway responses are classified and test a sample."
        actions={<Button ref={createButton} type="button" className="min-h-11 [--button-fg:var(--eclipse)]"
          isDisabled={pending !== null} onPress={(event) => openEditor(null, event.target)}>Add Rule</Button>} />
      <section aria-labelledby="tester-heading" className="mb-6 min-w-0 space-y-4">
        <h2 id="tester-heading" className="text-base font-semibold">Rule tester</h2>
        {readErrors.providers ? <ConsoleFeedback state={providers ? 'stale' : 'partial'} title="Couldn't refresh provider scopes."
          description={readErrors.providers} onRetry={() => void load('providers')} retryLabel="Retry providers" /> : null}
        <Form validationBehavior="aria" onSubmit={(event) => void classify(event)} className="min-w-0 space-y-3" aria-busy={testing}>
          <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
            <ConsoleSelect label="Provider context" value={testProvider} options={choicesFor(testProvider, 'Global rules only')}
              onChange={setTestProvider} isDisabled={testing} />
            <TextField type="number" name="test-status" value={testStatus} isRequired isDisabled={testing}
              isInvalid={!!testStatusError} onChange={(value) => { setTestStatus(value); setTestStatusError(''); }}>
              <Label>HTTP status</Label><Input className="w-full" min={100} max={999} step={1} />
              {testStatusError ? <FieldError>{testStatusError}</FieldError> : null}
            </TextField>
            <ConsoleTextField label="Retry-After header" description="Optional" value={testRetryAfter} onChange={setTestRetryAfter} isDisabled={testing} />
          </div>
          <TextField isDisabled={testing} value={testBody} onChange={setTestBody}>
            <Label>Sample response body (JSON or SSE)</Label>
            <TextArea className="w-full font-mono text-xs" spellCheck={false} rows={3} autoComplete="off" />
          </TextField>
          <Button type="submit" variant="secondary" className="min-h-11 text-foreground" isPending={testing} isDisabled={testing}>
            {testing ? 'Classifying…' : 'Classify Sample'}
          </Button>
        </Form>
        {testError ? <ConsoleFeedback state="error" title="Couldn't classify this sample." description={testError} /> : null}
        {testResult ? (
          <div role="status"><dl className="grid min-w-0 gap-3 rounded-lg bg-surface-secondary p-4 text-sm sm:grid-cols-3">
            <div><dt className="font-medium">Action</dt><dd><code className="break-all text-xs">{testResult.action}</code></dd></div>
            <div><dt className="font-medium">Matched rule</dt><dd>{testResult.rule_id === null ? 'Default fallback' : '#' + testResult.rule_id}</dd></div>
            <div><dt className="font-medium">Cooldown</dt><dd>{testResult.cooldown_s === null ? 'None' : testResult.cooldown_s + ' seconds'}</dd></div>
            <div className="min-w-0 sm:col-span-3"><dt className="font-medium">Reason</dt><dd className="wrap-anywhere whitespace-pre-wrap">{testResult.reason || 'None returned'}</dd></div>
          </dl></div>
        ) : null}
      </section>

      <section aria-labelledby="rules-heading" className="min-w-0 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 id="rules-heading" className="text-base font-semibold">Classification rules</h2>
          <Button type="button" variant="outline" isDisabled={loading.rules || pending !== null}
            onPress={() => void load('rules')}>Refresh rules</Button>
        </div>
        {pending === 'toggle' ? <ConsoleFeedback state="loading" title="Updating rule…" /> : null}
        {notice ? <p role="status" className="text-sm">{notice}</p> : null}
        {mutationError && !draft && !deleteTarget ? <ConsoleFeedback state="error" title="Couldn't update the rule." description={mutationError} /> : null}
        <ConsoleDataRegion label="Error rules" state={loading.rules ? 'loading' : readErrors.rules ? 'error' : 'ready'}
          rows={rules ?? []} columns={columns} rowKey={(rule) => rule.id} statusMessage={readErrors.rules}
          onRetry={readErrors.rules ? () => void load('rules') : undefined}
          emptyState={{ kind: 'empty', title: 'No error rules configured', description: 'Add a rule to classify provider responses.' }} />
      </section>

      <ConsoleModal open={!!draft} onOpenChange={(open) => { if (!open && !writeRequest.current) closeEditor(); }}
        title={editing ? 'Edit Error Rule' : 'Add Error Rule'} dismissable={pending !== 'save'}
        footer={<>
          <Button type="button" variant="tertiary" isDisabled={pending === 'save'} onPress={closeEditor}>Cancel</Button>
          <Button type="submit" form="error-rule-editor" className="[--button-fg:var(--eclipse)]" isDisabled={pending !== null}
            isPending={pending === 'save'}>{pending === 'save' ? 'Saving…' : editing ? 'Save Rule' : 'Create Rule'}</Button>
        </>}>
        {draft ? (
          <Form ref={editorForm} id="error-rule-editor" validationBehavior="aria" onSubmit={saveRule} className="min-w-0 space-y-4" aria-busy={pending === 'save'}>
            {mutationError ? <ConsoleFeedback state="error" title="Couldn't save the rule. Your edits are still available." description={mutationError} /> : null}
            <fieldset className="min-w-0 space-y-4" disabled={pending === 'save'}>
              <div className="grid gap-3 sm:grid-cols-2">
                <ConsoleSelect label="Scope" value={draft.provider} options={choicesFor(draft.provider, 'Global (all providers)')} onChange={(value) => setField('provider', value)} />
                <TextField name="priority" type="number" value={draft.priority} isRequired isInvalid={!!fieldErrors.priority}
                  onChange={(value) => setField('priority', value)}>
                  <Label>Priority (lower first)</Label><Input className="w-full" min={0} max={100_000} step={1} />
                  {fieldErrors.priority ? <FieldError>{fieldErrors.priority}</FieldError> : null}
                </TextField>
                <ConsoleSelect label="Action" value={draft.action} options={actionOptions} onChange={(value) => setField('action', value as ErrorAction)} />
                {draft.action === 'RATE_LIMITED' ? (
                  <TextField name="cooldown" type="number" value={draft.cooldown} isRequired isInvalid={!!fieldErrors.cooldown}
                    onChange={(value) => setField('cooldown', value)}>
                    <Label>Cooldown (seconds)</Label><Input className="w-full" min={1} max={604_800} step={1} />
                    {fieldErrors.cooldown ? <FieldError>{fieldErrors.cooldown}</FieldError> : null}
                  </TextField>
                ) : null}
              </div>
              <TextField name="status" value={draft.status} isInvalid={!!fieldErrors.status} onChange={(value) => setField('status', value)}>
                <Label>HTTP status codes</Label><Input className="w-full" placeholder="429, 500-599" />
                <p className="text-xs text-foreground/80">Use single codes or inclusive ranges, separated by commas or whitespace. Leave blank for any status.</p>
                {fieldErrors.status ? <FieldError>{fieldErrors.status}</FieldError> : null}
              </TextField>
              <TextField name="regex" value={draft.regex} isInvalid={!!fieldErrors.regex} onChange={(value) => setField('regex', value)}>
                <Label>Body regex (case-insensitive)</Label>
                <TextArea className="w-full font-mono text-xs" rows={3} spellCheck={false} />
                {fieldErrors.regex ? <FieldError className="wrap-anywhere">{fieldErrors.regex}</FieldError> : null}
              </TextField>
              <ConsoleTextField label="Note" value={draft.note} onChange={(value) => setField('note', value)} />
              <Checkbox className="min-h-11" isSelected={draft.enabled} onChange={(value) => setField('enabled', value)}>
                <Checkbox.Content><Checkbox.Control><Checkbox.Indicator /></Checkbox.Control>Enabled</Checkbox.Content>
              </Checkbox>
            </fieldset>
          </Form>
        ) : null}
      </ConsoleModal>

      <ConsoleConfirmDialog key={deleteTarget?.id ?? 'none'} open={!!deleteTarget} onOpenChange={(open) => { if (!open) closeDelete(); }}
        title="Delete error rule?" description="Delete this error classification rule?"
        target={deleteTarget ? 'Rule #' + deleteTarget.id : ''} effect="" confirmLabel="Delete rule" cancelLabel="Keep rule"
        errorMessage={deleteTarget ? mutationError : undefined} isPending={pending === 'delete'}
        onConfirm={async () => {
          if (!deleteTarget) return;
          await changeRule('delete', (signal) => api.del('/rules/' + deleteTarget.id, { signal }), 'Error rule deleted.', () => {
            setRules((current) => current?.filter((rule) => rule.id !== deleteTarget.id) ?? null);
            opener.current = createButton.current;
          });
        }} />
    </div>
  );
}
