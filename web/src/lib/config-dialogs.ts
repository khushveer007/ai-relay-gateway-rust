import { useId, useRef, useState, type RefObject } from 'react';

export function useMenuButtons() {
  const buttons = useRef(new Map<number, HTMLButtonElement>());
  return {
    get: (id: number) => buttons.current.get(id) ?? null,
    ref: (id: number) => (element: HTMLButtonElement | null) => { if (element) buttons.current.set(id, element); else buttons.current.delete(id); },
  };
}

type ButtonRef = RefObject<HTMLButtonElement | null>;
export function useTrigger(fallback: ButtonRef, secondary?: ButtonRef) {
  const opener = useRef<HTMLElement | null>(null);
  const remember = (target: Element | null) => { opener.current = target instanceof HTMLElement ? target : null; };
  const restore = () => {
    const prior = opener.current;
    requestAnimationFrame(() => {
      if (prior?.isConnected) prior.focus();
      else if (secondary && (!fallback.current || fallback.current.disabled)) secondary.current?.focus();
      else fallback.current?.focus();
    });
  };
  return { remember, restore };
}

export function useEditor<Row, Draft>(fallback: ButtonRef, initial: Draft) {
  const formId = useId(); const trigger = useTrigger(fallback);
  const [modalOpen, setModalOpen] = useState(false); const [editing, setEditing] = useState<Row | null>(null); const [draft, setDraft] = useState(initial);
  const [formError, setFormError] = useState('');
  function open(row: Row | null, target: Element | null, next: Draft) {
    trigger.remember(target);
    setEditing(row); setDraft(next); setFormError(''); setModalOpen(true);
  }
  function close() { setModalOpen(false); trigger.restore(); }
  function field<K extends keyof Draft>(key: K) { return { value: draft[key], onChange: (value: Draft[K]) => setDraft((prior) => ({ ...prior, [key]: value })) }; }
  return { formId, modalOpen, editing, draft, setDraft, formError, setFormError, open, close, field };
}

export function useRemoval<Row>(fallback: ButtonRef, secondary?: ButtonRef) {
  const trigger = useTrigger(fallback, secondary); const [target, setTarget] = useState<Row | null>(null); const [errorMessage, setError] = useState('');
  function open(row: Row, button: Element | null) {
    trigger.remember(button);
    setError(''); setTarget(row);
  }
  function dialog(remove: (row: Row) => Promise<void>) {
    return {
      open: !!target, target: '', effect: '', errorMessage,
      onOpenChange: (open: boolean) => {
        if (open) return;
        setTarget(null);
        trigger.restore();
      },
      onConfirm: async () => { if (!target) return; try { await remove(target); } catch (error) { setError((error as Error).message); throw error; } },
    };
  }
  return { target, open, dialog, focusFallback: () => trigger.remember(fallback.current) };
}
