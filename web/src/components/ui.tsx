import React, { createContext, useCallback, useContext, useEffect, useState } from 'react';
import { clsx, type ClassValue } from 'clsx';
import { twMerge } from 'tailwind-merge';
import { Check, Copy, X } from 'lucide-react';

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}

// ---------------- Toast Notification System ----------------

interface ToastItem {
  id: number;
  kind: 'info' | 'success' | 'error';
  message: string;
}

const ToastCtx = createContext<{
  toast: (message: string, kind?: 'info' | 'success' | 'error') => void;
  clear: () => void;
}>({ toast: () => {}, clear: () => {} });

export function ToastProvider({ children }: { children: React.ReactNode }) {
  const [items, setItems] = useState<ToastItem[]>([]);
  const toast = useCallback((message: string, kind: 'info' | 'success' | 'error' = 'info') => {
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
        className="legacy-notifications fixed bottom-20 left-4 right-4 z-50 flex flex-col gap-2 sm:bottom-4 sm:left-auto sm:right-4 sm:max-w-sm"
      >
        {items.map((item) => (
          <div
            key={item.id}
            className={cn(
              'flex items-center justify-between gap-3 rounded-xl border px-4 py-3 text-sm shadow-lg backdrop-blur-sm transition-all',
              item.kind === 'error'
                ? 'border-red-500/40 bg-red-950/95 text-red-100'
                : item.kind === 'success'
                  ? 'border-emerald-500/40 bg-emerald-950/95 text-emerald-100'
                  : 'border-[var(--border)] bg-[var(--surface)] text-[var(--fg)]',
            )}
          >
            <span>{item.message}</span>
            <button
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

// ---------------- Core shadcn/ui-inspired Primitives ----------------

export function Card({ className, children }: { className?: string; children: React.ReactNode }) {
  return (
    <div className={cn('rounded-xl border border-[var(--border)] bg-[var(--surface)] shadow-xs', className)}>
      {children}
    </div>
  );
}

export function Button({
  variant = 'default',
  size = 'md',
  className,
  ...props
}: React.ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: 'default' | 'secondary' | 'outline' | 'ghost' | 'danger';
  size?: 'sm' | 'md' | 'icon';
}) {
  const variants = {
    default: 'bg-[var(--accent)] text-[var(--accent-fg)] hover:opacity-90 border-transparent',
    secondary: 'bg-[var(--surface-2)] text-[var(--fg)] hover:opacity-85 border-transparent',
    outline: 'bg-transparent text-[var(--fg)] border-[var(--border)] hover:bg-[var(--surface-2)]',
    ghost: 'bg-transparent text-[var(--muted)] border-transparent hover:bg-[var(--surface-2)] hover:text-[var(--fg)]',
    danger: 'bg-[var(--danger)] text-white hover:opacity-90 border-transparent',
  };
  const sizes = {
    sm: 'min-h-9 sm:min-h-8 px-3 sm:px-2.5 text-xs',
    md: 'min-h-10 sm:min-h-9 px-4 sm:px-3.5 text-sm',
    icon: 'h-10 w-10 sm:h-8 sm:w-8 p-0',
  };
  return (
    <button
      {...props}
      className={cn(
        'inline-flex items-center justify-center gap-1.5 rounded-lg border font-medium transition-colors disabled:opacity-50 disabled:cursor-not-allowed cursor-pointer touch-manipulation',
        variants[variant],
        sizes[size],
        className,
      )}
    />
  );
}

export function Badge({
  tone = 'neutral',
  className,
  children,
}: {
  tone?: 'neutral' | 'success' | 'warning' | 'danger' | 'info';
  className?: string;
  children: React.ReactNode;
}) {
  const tones = {
    neutral: 'bg-[var(--surface-2)] text-[var(--muted)] border-[var(--border)]',
    success: 'bg-emerald-500/15 text-emerald-600 dark:text-emerald-400 border-emerald-500/30',
    warning: 'bg-amber-500/15 text-amber-700 dark:text-amber-400 border-amber-500/30',
    danger: 'bg-red-500/15 text-red-600 dark:text-red-400 border-red-500/30',
    info: 'bg-blue-500/15 text-blue-600 dark:text-blue-400 border-blue-500/30',
  };
  return (
    <span
      className={cn(
        'inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-xs font-medium whitespace-nowrap',
        tones[tone],
        className,
      )}
    >
      {children}
    </span>
  );
}

export function StatusBadge({ status }: { status: string }) {
  const s = status.toLowerCase();
  if (s === 'active' || s === 'healthy' || s === 'closed' || s === 'ok') {
    return <Badge tone="success">{status}</Badge>;
  }
  if (s === 'rate_limited' || s === 'half_open' || s === 'degraded' || s === 'warning') {
    return <Badge tone="warning">{status}</Badge>;
  }
  if (s === 'exhausted' || s === 'invalid' || s === 'open' || s === 'unhealthy' || s === 'error') {
    return <Badge tone="danger">{status}</Badge>;
  }
  return <Badge tone="neutral">{status}</Badge>;
}

export function Input({ className, ...props }: React.InputHTMLAttributes<HTMLInputElement>) {
  return (
    <input
      {...props}
      className={cn(
        'min-h-10 sm:min-h-9 w-full rounded-lg border border-[var(--border)] bg-[var(--bg)] px-3 text-base sm:text-sm text-[var(--fg)] placeholder:text-[var(--muted)] focus:outline-none focus:ring-2 focus:ring-[var(--accent)]/40',
        className,
      )}
    />
  );
}

export function Textarea({ className, ...props }: React.TextareaHTMLAttributes<HTMLTextAreaElement>) {
  return (
    <textarea
      {...props}
      className={cn(
        'w-full rounded-lg border border-[var(--border)] bg-[var(--bg)] p-2.5 text-base sm:text-sm text-[var(--fg)] placeholder:text-[var(--muted)] focus:outline-none focus:ring-2 focus:ring-[var(--accent)]/40',
        className,
      )}
    />
  );
}

export function Select({ className, ...props }: React.SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <select
      {...props}
      className={cn(
        'min-h-10 sm:min-h-9 rounded-lg border border-[var(--border)] bg-[var(--bg)] px-3 sm:px-2.5 text-base sm:text-sm text-[var(--fg)] focus:outline-none focus:ring-2 focus:ring-[var(--accent)]/40',
        className,
      )}
    />
  );
}

export function Field({
  label,
  hint,
  children,
}: {
  label: string;
  hint?: string;
  children: React.ReactNode;
}) {
  return (
    <label className="flex flex-col gap-1.5 text-sm">
      <span className="font-medium text-[var(--fg)]">{label}</span>
      {children}
      {hint && <span className="text-xs text-[var(--muted)]">{hint}</span>}
    </label>
  );
}

export function Modal({
  open,
  onClose,
  title,
  children,
  maxWidth = 'max-w-2xl',
}: {
  open: boolean;
  onClose: () => void;
  title: string;
  children: React.ReactNode;
  maxWidth?: string;
}) {
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, onClose]);

  if (!open) return null;
  return (
    <div
      className="fixed inset-0 z-50 flex items-end justify-center bg-black/60 p-0 backdrop-blur-xs sm:items-center sm:p-4"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className={cn(
          'flex max-h-[92dvh] w-full flex-col overflow-hidden rounded-t-2xl border border-[var(--border)] bg-[var(--surface)] shadow-2xl sm:max-h-[90vh] sm:rounded-xl',
          maxWidth,
        )}
      >
        <div className="flex items-center justify-between border-b border-[var(--border)] px-4 py-3.5 sm:px-5">
          <h3 className="text-base font-semibold pr-2">{title}</h3>
          <Button variant="ghost" size="icon" onClick={onClose} aria-label="Close modal">
            <X className="h-4 w-4" />
          </Button>
        </div>
        <div className="overflow-y-auto p-4 pb-safe sm:p-5">{children}</div>
      </div>
    </div>
  );
}

export function CopyButton({ value, label = 'Copy' }: { value: string; label?: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <Button
      type="button"
      variant="outline"
      size="sm"
      onClick={async () => {
        try {
          await navigator.clipboard.writeText(value);
          setCopied(true);
          setTimeout(() => setCopied(false), 1800);
        } catch {
          // ignore clipboard errors
        }
      }}
    >
      {copied ? <Check className="h-3.5 w-3.5 text-emerald-500" /> : <Copy className="h-3.5 w-3.5" />}
      {copied ? 'Copied' : label}
    </Button>
  );
}

export function PageHeader({
  title,
  description,
  actions,
}: {
  title: string;
  description?: string;
  actions?: React.ReactNode;
}) {
  return (
    <div className="mb-5 flex flex-col gap-3 sm:mb-6 sm:flex-row sm:items-start sm:justify-between">
      <div className="min-w-0">
        <h1 className="text-lg font-semibold tracking-tight sm:text-xl">{title}</h1>
        {description && <p className="mt-1 text-xs sm:text-sm text-[var(--muted)]">{description}</p>}
      </div>
      {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
    </div>
  );
}
