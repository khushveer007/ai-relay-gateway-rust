import { useCallback, useEffect, useRef, useState } from 'react';
import { api, type ErrorRuleDTO, type GatewayKeyDTO, type ProviderDTO, type ProviderKeyDTO, type RouteDTO } from '@/lib/api';
// Replace in-flight reads while retaining the last successful value for stale views.
export function useConfigRead<T>(fetchData: (signal: AbortSignal) => Promise<T>) {
  const [data, setData] = useState<T | null>(null); const [error, setError] = useState<string>(); const [loading, setLoading] = useState(true);
  const active = useRef<AbortController | null>(null);
  const reload = useCallback(async () => {
    active.current?.abort();
    const request = new AbortController();
    active.current = request;
    setLoading(true); setError(undefined);
    try {
      const result = await fetchData(request.signal);
      if (request.signal.aborted) return;
      setData(result);
      return result;
    } catch (error) { if (!request.signal.aborted) setError((error as Error).message); } finally { if (!request.signal.aborted) setLoading(false); }
  }, [fetchData]);
  useEffect(() => { void reload(); return () => active.current?.abort(); }, [reload]);
  const state = loading ? 'loading' : error !== undefined ? 'error' : 'ready';
  return { data, setData, loading, error, reload, state } as const;
}

type Resources = { providers: ProviderDTO; routes: RouteDTO; keys: ProviderKeyDTO; 'gateway-keys': GatewayKeyDTO; rules: ErrorRuleDTO; };
export function useCollection<Key extends keyof Resources>(resource: Key) {
  type Row = Resources[Key];
  const read = useConfigRead(useCallback(async (signal: AbortSignal) => {
    const result = await api.get<Record<string, Row[]>>('/' + resource, { signal });
    return result[resource === 'gateway-keys' ? 'keys' : resource];
  }, [resource]));
  const loaded = read.data !== null;
  const update = (apply: (rows: Row[]) => Row[]) => read.setData((rows) => rows && apply(rows));
  const remove = (id: number) => update((rows) => rows.filter((row) => row.id !== id));
  const state = loaded && read.state === 'error' ? 'stale' : read.state;
  return { ...read, rows: read.data ?? [], state, loaded, remove, update } as const;
}

type Work = (signal: AbortSignal) => Promise<void>;
type OnError = (message: string, error: unknown) => void;
// The ref blocks double submits even before React renders the pending state.
// Writes that must complete after navigation can omit signal from the API call.
export function useOperations<Action extends string>() {
  const requests = useRef(new Map<number, AbortController>()); const [pending, setPending] = useState<Partial<Record<number, Action>>>({});
  useEffect(() => () => { for (const request of requests.current.values()) request.abort(); requests.current.clear(); }, []);
  const busy = (id: number) => requests.current.has(id);
  async function run(id: number, action: Action, work: Work, onError?: OnError) {
    if (busy(id)) return;
    const request = new AbortController();
    requests.current.set(id, request);
    setPending((current) => ({ ...current, [id]: action }));
    try { await work(request.signal); } catch (error) {
      if (request.signal.aborted) return;
      if (!onError) throw error;
      onError((error as Error).message, error);
    } finally {
      if (requests.current.get(id) === request) { requests.current.delete(id); setPending((current) => ({ ...current, [id]: undefined })); }
    }
  }
  return { busy, pending, run };
}

export function useOperation<Action extends string>() {
  const { busy, pending, run } = useOperations<Action>();
  return { busy: () => busy(0), pending: pending[0] ?? null, run: (action: Action, work: Work, onError?: OnError) => run(0, action, work, onError) };
}
