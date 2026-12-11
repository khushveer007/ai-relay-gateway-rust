import type { FormEvent, ReactNode } from 'react';
import { createContext, useCallback, useContext, useId, useLayoutEffect, useRef, useState } from 'react';
import { Moon, Sun, X } from 'lucide-react';
import {
  Alert,
  AlertDialog,
  Button,
  Description,
  Dropdown,
  FieldError,
  Form,
  Input,
  Label,
  ListBox,
  Modal,
  Select,
  Skeleton,
  Spinner,
  Table,
  TextArea,
  TextField,
  Tooltip,
} from '@heroui/react';

export type ThemeMode = 'light' | 'dark';

export function ThemeCommand({
  mode,
  onToggle,
}: {
  mode: ThemeMode;
  onToggle: () => void;
}) {
  const label = mode === 'light' ? 'Switch to dark mode' : 'Switch to light mode';

  return (
    <Tooltip delay={500}>
      <Button
        aria-label={label}
        isIconOnly
        onPress={onToggle}
        variant="tertiary"
      >
        {mode === 'light' ? <Moon aria-hidden="true" className="size-5" /> : <Sun aria-hidden="true" className="size-5" />}
      </Button>
      <Tooltip.Content>{label}</Tooltip.Content>
    </Tooltip>
  );
}

export function ConsolePageHeader({
  title,
  description,
  actions,
}: {
  title: string;
  description?: string;
  actions?: ReactNode;
}) {
  return (
    <header className="mb-6 flex min-w-0 flex-col gap-4 sm:flex-row sm:items-start sm:justify-between">
      <div className="min-w-0">
        <h1 className="break-words text-2xl/[1.2] font-semibold text-foreground">
          {title}
        </h1>
        {description ? <p className="mt-1 max-w-3xl break-words text-base text-foreground/80">{description}</p> : null}
      </div>
      {actions ? <div className="flex min-w-0 flex-wrap items-center gap-2">{actions}</div> : null}
    </header>
  );
}

export type ConsoleFeedbackState = 'loading' | 'error' | 'partial' | 'stale';

export function ConsoleFeedback({
  state,
  title,
  description,
  onRetry,
  retryLabel = 'Retry',
}: {
  state: ConsoleFeedbackState;
  title: string;
  description?: string;
  onRetry?: () => void;
  retryLabel?: string;
}) {
  if (state === 'loading') {
    return (
      <div role="status" aria-live="polite" className="flex min-w-0 items-center gap-3 py-3 text-sm text-muted">
        <Spinner size="sm" aria-hidden="true" />
        <span className="break-words">{title}</span>
        {description ? <span className="sr-only">{description}</span> : null}
      </div>
    );
  }

  const status = state === 'error' ? 'danger' : state === 'partial' ? 'warning' : 'default';

  return (
    <Alert role={state === 'error' ? 'alert' : undefined} status={status}>
      <Alert.Indicator />
      <Alert.Content>
        <Alert.Title>{title}</Alert.Title>
        {description ? <Alert.Description className="break-words">{description}</Alert.Description> : null}
      </Alert.Content>
      {onRetry ? (
        <Button onPress={onRetry} size="sm" variant="outline">
          {retryLabel}
        </Button>
      ) : null}
    </Alert>
  );
}

export interface ConsoleTableColumn<Row> {
  key: string;
  label: string;
  isRowHeader?: boolean;
  render: (row: Row) => ReactNode;
}

export interface ConsoleEmptyState {
  kind: 'empty' | 'filtered-empty';
  title: string;
  description?: string;
  action?: ReactNode;
}

export function ConsoleDataRegion<Row>({
  label,
  state,
  columns,
  rows,
  rowKey,
  emptyState,
  statusMessage,
  onRetry,
}: {
  label: string;
  state: 'loading' | 'ready' | 'partial' | 'stale' | 'error';
  columns: ConsoleTableColumn<Row>[];
  rows: Row[];
  rowKey: (row: Row) => string | number;
  emptyState: ConsoleEmptyState;
  statusMessage?: string;
  onRetry?: () => void;
}) {
  const hasRows = rows.length > 0;

  const hintId = useId();
  const scrollRegion = useRef<HTMLDivElement>(null);
  const [overflows, setOverflows] = useState(false);

  useLayoutEffect(() => {
    const region = scrollRegion.current;
    if (!region) return;
    const measure = () => setOverflows(region.scrollWidth > region.clientWidth + 1);
    const observer = new ResizeObserver(measure);
    observer.observe(region);
    if (region.firstElementChild) observer.observe(region.firstElementChild);
    measure();
    return () => observer.disconnect();
  }, [rows, columns, state]);

  if (state === 'error' && !hasRows) {
    return (
      <section aria-label={label}>
        <ConsoleFeedback
          description={statusMessage}
          onRetry={onRetry}
          state="error"
          title="Couldn't load this data."
        />
      </section>
    );
  }

  const feedback = state === 'loading' && !hasRows
    ? null
    : state === 'loading'
      ? { state: 'loading' as const, title: statusMessage ?? 'Refreshing data…' }
      : state === 'partial'
        ? { state: 'partial' as const, title: statusMessage ?? 'Some data is unavailable.' }
        : state === 'stale'
          ? { state: 'stale' as const, title: statusMessage ?? 'Showing the last successful results.' }
          : state === 'error'
            ? { state: 'error' as const, title: 'Refresh failed. Showing the last successful results.', description: statusMessage }
            : null;

  return (
    <section aria-busy={state === 'loading'} className="min-w-0 space-y-3">
      {feedback ? <ConsoleFeedback {...feedback} onRetry={onRetry} /> : null}
      {overflows ? <p id={hintId} className="text-sm text-foreground/80">Scroll table horizontally</p> : null}
      {state === 'loading' && !hasRows ? (
        <>
        <p role="status" aria-live="polite" className="sr-only">Loading {label}.</p>
        <Table aria-busy="true">
          <Table.ScrollContainer
            role="region"
            aria-label={label}
            aria-describedby={overflows ? hintId : undefined}
            ref={scrollRegion}
            tabIndex={0}
            className="focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent"
          >
            <Table.Content aria-label={label} className="min-w-full">
              <Table.Header>
                {columns.map((column) => (
                  <Table.Column className="text-sm text-foreground" key={column.key} isRowHeader={column.isRowHeader}>
                    {column.label}
                  </Table.Column>
                ))}
              </Table.Header>
              <Table.Body>
                {[0, 1, 2].map((row) => (
                  <Table.Row key={row} id={`loading-${row}`}>
                    {columns.map((column) => (
                      <Table.Cell key={column.key}>
                        <Skeleton className="h-4 max-w-40 rounded-md" />
                      </Table.Cell>
                    ))}
                  </Table.Row>
                ))}
              </Table.Body>
            </Table.Content>
          </Table.ScrollContainer>
        </Table>
        </>
      ) : (
        <div className="min-w-0 rounded-lg">
          <Table>
            <Table.ScrollContainer
              role="region"
              aria-label={label}
              aria-describedby={overflows ? hintId : undefined}
              ref={scrollRegion}
              tabIndex={0}
              className="focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent"
            >
              <Table.Content aria-label={label} className="min-w-full">
                <Table.Header>
                  {columns.map((column) => (
                    <Table.Column className="text-sm text-foreground" key={column.key} isRowHeader={column.isRowHeader}>
                      {column.label}
                    </Table.Column>
                  ))}
                </Table.Header>
                <Table.Body>
                  {hasRows ? rows.map((row) => (
                    <Table.Row key={rowKey(row)} id={String(rowKey(row))}>
                      {columns.map((column) => (
                        <Table.Cell key={column.key}>
                          {column.render(row)}
                        </Table.Cell>
                      ))}
                    </Table.Row>
                  )) : (
                    <Table.Row id="empty-state">
                      <Table.Cell colSpan={columns.length}>
                        <div className="space-y-1 py-5 text-center">
                          <p className="text-sm font-medium text-foreground">{emptyState.title}</p>
                          {emptyState.description ? <p className="break-words text-sm text-muted">{emptyState.description}</p> : null}
                          {emptyState.action ? <div className="pt-2">{emptyState.action}</div> : null}
                        </div>
                      </Table.Cell>
                    </Table.Row>
                  )}
                </Table.Body>
              </Table.Content>
            </Table.ScrollContainer>
          </Table>
        </div>
      )}
    </section>
  );
}

export function ConsoleTextField({
  label,
  value,
  onChange,
  description,
  error,
  type = 'text',
  isRequired,
  isDisabled,
  isReadOnly,
  placeholder,
  step,
  min,
  max,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  description?: string;
  error?: string;
  type?: string;
  isRequired?: boolean;
  isDisabled?: boolean;
  isReadOnly?: boolean;
  placeholder?: string;
  step?: number | 'any';
  min?: number;
  max?: number;
}) {
  return (
    <TextField
      className="min-w-0"
      isDisabled={isDisabled}
      isInvalid={Boolean(error)}
      isReadOnly={isReadOnly}
      isRequired={isRequired}
      onChange={onChange}
      type={type}
      value={value}
    >
      <Label>{label}</Label>
      <Input className="w-full" max={max} min={min} placeholder={placeholder} step={step} />
      {description ? <Description className="break-words">{description}</Description> : null}
      {error ? <FieldError>{error}</FieldError> : null}
    </TextField>
  );
}

export function ConsoleSelect({
  label,
  value,
  options,
  onChange,
  isDisabled,
}: {
  label: string;
  value: string;
  options: ReadonlyArray<{ value: string; label: string }>;
  onChange: (value: string) => void;
  isDisabled?: boolean;
}) {
  return (
    <Select
      className="min-w-0"
      isDisabled={isDisabled}
      onChange={(key) => { if (typeof key === 'string') onChange(key); }}
      value={value}
    >
      <Label>{label}</Label>
      <Select.Trigger className="min-h-11 w-full">
        <Select.Value />
        <Select.Indicator />
      </Select.Trigger>
      <Select.Popover>
        <ListBox>
          {options.map((option) => (
            <ListBox.Item id={option.value} key={option.value} textValue={option.label}>
              <Label>{option.label}</Label>
              <ListBox.ItemIndicator />
            </ListBox.Item>
          ))}
        </ListBox>
      </Select.Popover>
    </Select>
  );
}

export function ConsoleTextarea({
  label,
  value,
  onChange,
  description,
  isRequired,
  error,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  description?: string;
  isRequired?: boolean;
  error?: string;
}) {
  return (
    <TextField className="min-w-0" isInvalid={Boolean(error)} isRequired={isRequired} onChange={onChange} value={value}>
      <Label>{label}</Label>
      <TextArea autoComplete="off" className="w-full font-mono" rows={3} spellCheck={false} />
      {description ? <Description className="break-words">{description}</Description> : null}
      {error ? <FieldError>{error}</FieldError> : null}
    </TextField>
  );
}

export function ConsoleForm({
  children,
  id,
  onSubmit,
  isPending = false,
  isSubmitDisabled = false,
}: {
  children: ReactNode;
  id: string;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
  isPending?: boolean;
  isSubmitDisabled?: boolean;
}) {
  return (
    <Form aria-busy={isPending} className="min-w-0" id={id} onSubmit={(event) => {
      if (isPending || isSubmitDisabled) {
        event.preventDefault();
        return;
      }
      onSubmit(event);
    }}>
      <fieldset disabled={isPending} className="min-w-0 space-y-4">
        {children}
      </fieldset>
    </Form>
  );
}

export function ConsoleFormActions({
  form,
  submitLabel,
  pendingLabel = 'Saving…',
  isPending = false,
  isSubmitDisabled = false,
  onCancel,
}: {
  form: string;
  submitLabel: string;
  pendingLabel?: string;
  isPending?: boolean;
  isSubmitDisabled?: boolean;
  onCancel: () => void;
}) {
  return (
    <>
      <Button className="min-h-11" isDisabled={isPending} onPress={onCancel} variant="tertiary">Cancel</Button>
      <Button className="min-h-11 [--button-fg:var(--eclipse)]" form={form} isDisabled={isPending || isSubmitDisabled} isPending={isPending} type="submit">
        {isPending ? pendingLabel : submitLabel}
      </Button>
    </>
  );
}

export function ConsoleModal({
  trigger,
  open,
  onOpenChange,
  title,
  children,
  footer,
  closeLabel = 'Close dialog',
  dismissable = true,
}: {
  trigger?: ReactNode;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  children: ReactNode;
  footer?: ReactNode;
  closeLabel?: string;
  dismissable?: boolean;
}) {
  return (
    <Modal.Root isOpen={open} onOpenChange={onOpenChange}>
      {trigger ? <Modal.Trigger>{trigger}</Modal.Trigger> : null}
      <Modal.Backdrop isDismissable={dismissable} isKeyboardDismissDisabled={!dismissable}>
        <Modal.Container scroll="inside" size="lg">
          <Modal.Dialog>
            <Modal.CloseTrigger aria-label={closeLabel} />
            <Modal.Header>
              <Modal.Heading>{title}</Modal.Heading>
            </Modal.Header>
            <Modal.Body className="min-w-0">{children}</Modal.Body>
            {footer ? <Modal.Footer>{footer}</Modal.Footer> : null}
          </Modal.Dialog>
        </Modal.Container>
      </Modal.Backdrop>
    </Modal.Root>
  );
}

export function ConsoleConfirmDialog({
  trigger,
  open,
  onOpenChange,
  title,
  description,
  target,
  effect,
  confirmLabel,
  cancelLabel = 'Cancel',
  errorMessage,
  isPending = false,
  onConfirm,
}: {
  trigger?: ReactNode;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  description: string;
  target: string;
  effect: string;
  confirmLabel: string;
  cancelLabel?: string;
  errorMessage?: string;
  isPending?: boolean;
  onConfirm: () => void | Promise<void>;
}) {
  const [submitting, setSubmitting] = useState(false);
  const [submissionError, setSubmissionError] = useState('');
  const confirmPending = isPending || submitting;

  const closeWhenAllowed = (nextOpen: boolean) => {
    if (!nextOpen && confirmPending) return;
    setSubmissionError('');
    onOpenChange(nextOpen);
  };

  const confirm = async () => {
    if (confirmPending) return;
    setSubmitting(true);
    setSubmissionError('');
    try {
      await onConfirm();
      onOpenChange(false);
    } catch {
      setSubmissionError("Couldn't confirm this change. Existing data was retained.");
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <AlertDialog.Root isOpen={open} onOpenChange={closeWhenAllowed}>
      {trigger ? <AlertDialog.Trigger>{trigger}</AlertDialog.Trigger> : null}
      <AlertDialog.Backdrop isDismissable={false} isKeyboardDismissDisabled={confirmPending}>
        <AlertDialog.Container>
          <AlertDialog.Dialog>
            <AlertDialog.Header>
              <AlertDialog.Icon status="danger" />
              <AlertDialog.Heading>{title}</AlertDialog.Heading>
            </AlertDialog.Header>
            <AlertDialog.Body className="break-words">
              <p>{description}</p>
              {target || effect ? <p className="mt-3"><strong>{target}</strong> {effect}</p> : null}
              {errorMessage || submissionError ? (
                <Alert className="mt-4" status="danger" role="alert">
                  <Alert.Indicator />
                  <Alert.Content>
                    <Alert.Title>Couldn't confirm this change.</Alert.Title>
                    <Alert.Description>{errorMessage || submissionError}</Alert.Description>
                  </Alert.Content>
                </Alert>
              ) : null}
            </AlertDialog.Body>
            <AlertDialog.Footer>
              <Button autoFocus isDisabled={confirmPending} slot="close" variant="tertiary">
                {cancelLabel}
              </Button>
              <Button isDisabled={confirmPending} isPending={confirmPending} onPress={() => void confirm()} variant="danger-soft">
                {confirmPending ? 'Working…' : confirmLabel}
              </Button>
            </AlertDialog.Footer>
          </AlertDialog.Dialog>
        </AlertDialog.Container>
      </AlertDialog.Backdrop>
    </AlertDialog.Root>
  );
}

export interface ConsoleAction {
  id: string;
  label: string;
  variant?: 'default' | 'danger';
}

export function ConsoleActionsMenu({
  label = 'Actions',
  accessibleLabel,
  isDisabled,
  triggerRef,
  actions,
  onAction,
}: {
  label?: string;
  accessibleLabel?: string;
  isDisabled?: boolean;
  triggerRef?: React.Ref<HTMLButtonElement>;
  actions: ConsoleAction[];
  onAction: (id: string) => void;
}) {
  return (
    <Dropdown>
      <Button className="min-h-11" aria-label={accessibleLabel} isDisabled={isDisabled} ref={triggerRef} variant="outline">{label}</Button>
      <Dropdown.Popover>
        <Dropdown.Menu onAction={(key) => onAction(String(key))}>
          {actions.map((action) => (
            <Dropdown.Item
              key={action.id}
              id={action.id}
              textValue={action.label}
              variant={action.variant}
            >
              <Label>{action.label}</Label>
            </Dropdown.Item>
          ))}
        </Dropdown.Menu>
      </Dropdown.Popover>
    </Dropdown>
  );
}

// Legacy-parity toast (D-02 fallback): fixed 4200ms, 5 newest, one polite live region.
type ToastKind = 'info' | 'success' | 'error';
interface ToastItem {
  id: number;
  kind: ToastKind;
  message: string;
}

const ToastCtx = createContext<{
  toast: (message: string, kind?: ToastKind) => void;
  clear: () => void;
}>({ toast: () => {}, clear: () => {} });

const toastTone: Record<ToastKind, string> = {
  error: 'border-danger/40 text-danger',
  success: 'border-success/40 text-success',
  info: 'border-border text-foreground',
};

export function ToastProvider({ children }: { children: ReactNode }) {
  const [items, setItems] = useState<ToastItem[]>([]);
  const toast = useCallback((message: string, kind: ToastKind = 'info') => {
    const id = Date.now() + Math.random();
    setItems((prev) => [...prev.slice(-4), { id, kind, message }]);
    setTimeout(() => {
      setItems((prev) => prev.filter((x) => x.id !== id));
    }, 4200);
  }, []);
  const clear = useCallback(() => setItems([]), []);

  return (
    <ToastCtx.Provider value={{ toast, clear }}>
      {children}
      <div
        role="status"
        aria-live="polite"
        className="fixed bottom-20 left-4 right-4 z-50 flex flex-col gap-2 sm:bottom-4 sm:left-auto sm:right-4 sm:max-w-sm"
      >
        {items.map((item) => (
          <div
            key={item.id}
            className={`flex items-center justify-between gap-3 rounded-xl border bg-surface px-4 py-3 text-sm shadow-lg ${toastTone[item.kind]}`}
          >
            <span>{item.message}</span>
            <button
              type="button"
              onClick={() => setItems((prev) => prev.filter((x) => x.id !== item.id))}
              className="shrink-0 p-1 opacity-70 hover:opacity-100"
              aria-label="Dismiss notification"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        ))}
      </div>
    </ToastCtx.Provider>
  );
}

export function useToast() {
  return useContext(ToastCtx);
}
