import { useCallback, useEffect, useRef, useState } from 'react';
import { api } from '@/lib/api';

export function useMonitoringRead<Data>(path: string) {
  const [state, setState] = useState<{ data: Data | null; pending: boolean; failed: boolean }>({
    data: null,
    pending: true,
    failed: false,
  });
  const active = useRef<AbortController | null>(null);
  const queued = useRef(false);

  const reload = useCallback(async (afterCurrent = false): Promise<void> => {
    if (afterCurrent && active.current) {
      queued.current = true;
      return;
    }

    active.current?.abort();
    const request = new AbortController();
    active.current = request;
    queued.current = false;
    setState((previous) => ({ ...previous, pending: true }));

    try {
      const data = await api.get<Data>(path, { signal: request.signal });
      if (!request.signal.aborted) setState({ data, pending: false, failed: false });
    } catch {
      if (!request.signal.aborted) {
        setState((previous) => ({ ...previous, pending: false, failed: true }));
      }
    } finally {
      if (!request.signal.aborted) {
        active.current = null;
        if (queued.current) void reload();
      }
    }
  }, [path]);

  useEffect(() => {
    void reload();
    return () => {
      active.current?.abort();
      active.current = null;
      queued.current = false;
    };
  }, [reload]);

  return { ...state, reload };
}
