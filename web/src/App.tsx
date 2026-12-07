import { useEffect, useState } from 'react';
import {
  Activity,
  BarChart3,
  Box,
  Database,
  GitBranch,
  HeartPulse,
  Key,
  KeyRound,
  Lock,
  LogOut,
  Menu,
  Moon,
  ScrollText,
  Server,
  Settings,
  ShieldAlert,
  Sun,
  X,
} from 'lucide-react';
import { api, setCsrfToken, setUnauthorizedHandler, type LogRowDTO } from '@/lib/api';
import { Button, Card, Input, useToast } from '@/components/ui';
import { OverviewPage } from '@/pages/OverviewPage';
import { ProvidersPage } from '@/pages/ProvidersPage';
import { ApiKeysPage } from '@/pages/ApiKeysPage';
import { GatewayKeysPage } from '@/pages/GatewayKeysPage';
import { RoutesPage } from '@/pages/RoutesPage';
import { ModelsPricingPage } from '@/pages/ModelsPricingPage';
import { ErrorRulesPage } from '@/pages/ErrorRulesPage';
import { LogsPage } from '@/pages/LogsPage';
import { AnalyticsPage } from '@/pages/AnalyticsPage';
import { HealthPage } from '@/pages/HealthPage';
import { SettingsPage } from '@/pages/SettingsPage';
import { BackupPage } from '@/pages/BackupPage';

type ViewId =
  | 'overview'
  | 'providers'
  | 'keys'
  | 'gateway-keys'
  | 'routes'
  | 'models'
  | 'rules'
  | 'logs'
  | 'analytics'
  | 'health'
  | 'settings'
  | 'backup';

const NAV_ITEMS: Array<{ id: ViewId; label: string; icon: React.ComponentType<{ className?: string }> }> = [
  { id: 'overview', label: 'Overview', icon: Activity },
  { id: 'providers', label: 'Providers', icon: Server },
  { id: 'keys', label: 'API Keys', icon: KeyRound },
  { id: 'gateway-keys', label: 'Gateway Keys', icon: Key },
  { id: 'routes', label: 'Routes', icon: GitBranch },
  { id: 'models', label: 'Models & Pricing', icon: Box },
  { id: 'rules', label: 'Error Rules', icon: ShieldAlert },
  { id: 'logs', label: 'Live Logs', icon: ScrollText },
  { id: 'analytics', label: 'Analytics', icon: BarChart3 },
  { id: 'health', label: 'Provider Health', icon: HeartPulse },
  { id: 'settings', label: 'Settings', icon: Settings },
  { id: 'backup', label: 'Backup & Restore', icon: Database },
];

function readHashView(): ViewId {
  const clean = window.location.hash.replace(/^#\/?/, '') as ViewId;
  return NAV_ITEMS.some((n) => n.id === clean) ? clean : 'overview';
}

export default function App() {
  const { toast } = useToast();
  const [authState, setAuthState] = useState<'checking' | 'signed-out' | 'signed-in'>('checking');
  const [view, setView] = useState<ViewId>(readHashView);
  const [mobileMenu, setMobileMenu] = useState(false);
  const [dark, setDark] = useState(() => {
    const saved = localStorage.getItem('gw_theme');
    if (saved) return saved === 'dark';
    return window.matchMedia('(prefers-color-scheme: dark)').matches;
  });

  const [password, setPassword] = useState('');
  const [loginError, setLoginError] = useState('');
  const [loggingIn, setLoggingIn] = useState(false);

  const [liveLogs, setLiveLogs] = useState<LogRowDTO[]>([]);
  const [liveTick, setLiveTick] = useState(0);
  const [sseConnected, setSseConnected] = useState(false);

  useEffect(() => {
    document.documentElement.classList.toggle('dark', dark);
    localStorage.setItem('gw_theme', dark ? 'dark' : 'light');
  }, [dark]);

  useEffect(() => {
    const onHash = () => setView(readHashView());
    window.addEventListener('hashchange', onHash);
    return () => window.removeEventListener('hashchange', onHash);
  }, []);

  useEffect(() => {
    setUnauthorizedHandler(() => {
      setAuthState('signed-out');
      setCsrfToken('');
    });
    api
      .get<{ ok: boolean; csrf_token: string }>('/session')
      .then((res) => {
        setCsrfToken(res.csrf_token);
        setAuthState('signed-in');
      })
      .catch(() => {
        setAuthState('signed-out');
      });
  }, []);

  // Connect live SSE event stream while signed in
  useEffect(() => {
    if (authState !== 'signed-in') return;
    const es = new EventSource('/api/admin/events', { withCredentials: true });
    es.onopen = () => setSseConnected(true);
    es.onerror = () => setSseConnected(false);
    es.addEventListener('request_log', (ev) => {
      try {
        const parsed = JSON.parse((ev as MessageEvent).data) as { payload?: LogRowDTO };
        if (parsed.payload) {
          setLiveLogs((prev) => [parsed.payload!, ...prev].slice(0, 100));
          setLiveTick((n) => n + 1);
        }
      } catch {
        // ignore malformed event
      }
    });
    es.addEventListener('key_status', () => {
      setLiveTick((n) => n + 1);
    });
    return () => {
      es.close();
      setSseConnected(false);
    };
  }, [authState]);

  const navigate = (next: ViewId) => {
    window.location.hash = `#/${next}`;
    setView(next);
    setMobileMenu(false);
  };

  const handleLogin = async (e: React.FormEvent) => {
    e.preventDefault();
    setLoggingIn(true);
    setLoginError('');
    try {
      const res = await api.post<{ ok: boolean; csrf_token: string }>('/login', { password });
      setCsrfToken(res.csrf_token);
      setPassword('');
      setAuthState('signed-in');
    } catch (err) {
      setLoginError((err as Error).message);
    } finally {
      setLoggingIn(false);
    }
  };

  const handleSignOut = async () => {
    try {
      await api.post('/logout');
    } catch {
      // ignore
    }
    setCsrfToken('');
    setAuthState('signed-out');
    toast('Signed out', 'info');
  };

  if (authState === 'checking') {
    return (
      <div className="flex min-h-dvh items-center justify-center text-sm text-[var(--muted)]">
        Connecting to AI Relay Gateway…
      </div>
    );
  }

  if (authState === 'signed-out') {
    return (
      <div className="flex min-h-dvh items-center justify-center p-4">
        <Card className="w-full max-w-sm p-6">
          <div className="mb-5 flex items-center justify-between">
            <div className="flex items-center gap-2.5">
              <div className="flex h-9 w-9 items-center justify-center rounded-lg bg-[var(--accent)] text-white">
                <Lock className="h-4 w-4" />
              </div>
              <div>
                <h1 className="text-base font-semibold">AI Relay Gateway</h1>
                <p className="text-xs text-[var(--muted)]">Admin Console</p>
              </div>
            </div>
            <Button variant="ghost" size="icon" onClick={() => setDark((d) => !d)} aria-label="Toggle theme">
              {dark ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
            </Button>
          </div>
          <form onSubmit={handleLogin} className="space-y-4">
            <div className="space-y-1.5">
              <label className="text-sm font-medium">Admin Password</label>
              <Input
                type="password"
                required
                autoFocus
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                placeholder="Enter admin password"
              />
            </div>
            {loginError && (
              <div className="rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-500">
                {loginError}
              </div>
            )}
            <Button type="submit" className="w-full" disabled={loggingIn}>
              {loggingIn ? 'Signing in…' : 'Sign In'}
            </Button>
          </form>
        </Card>
      </div>
    );
  }

  return (
    <div className="flex min-h-dvh">
      {/* Desktop Sidebar */}
      <aside className="hidden w-60 shrink-0 border-r border-[var(--border)] bg-[var(--surface)] lg:flex lg:flex-col">
        <div className="flex h-14 items-center justify-between border-b border-[var(--border)] px-4">
          <div className="flex items-center gap-2 font-semibold text-sm">
            <span className="inline-block h-2.5 w-2.5 rounded-full bg-emerald-500" />
            AI Relay Gateway
          </div>
          <Button variant="ghost" size="icon" onClick={() => setDark((d) => !d)} aria-label="Toggle theme">
            {dark ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
          </Button>
        </div>
        <nav className="flex-1 space-y-0.5 overflow-y-auto p-2.5">
          {NAV_ITEMS.map((item) => {
            const Icon = item.icon;
            const active = view === item.id;
            return (
              <button
                key={item.id}
                onClick={() => navigate(item.id)}
                className={`flex w-full items-center gap-2.5 rounded-lg px-3 py-2 text-sm font-medium transition-colors cursor-pointer ${
                  active
                    ? 'bg-[var(--accent)]/12 text-[var(--accent)]'
                    : 'text-[var(--muted)] hover:bg-[var(--surface-2)] hover:text-[var(--fg)]'
                }`}
              >
                <Icon className="h-4 w-4 shrink-0" />
                {item.label}
              </button>
            );
          })}
        </nav>
        <div className="border-t border-[var(--border)] p-3">
          <Button variant="outline" size="sm" className="w-full justify-start" onClick={() => void handleSignOut()}>
            <LogOut className="h-3.5 w-3.5" />
            Sign Out
          </Button>
        </div>
      </aside>

      {/* Mobile Header + Drawer */}
      <div className="flex min-w-0 flex-1 flex-col">
        <header className="flex h-14 items-center justify-between border-b border-[var(--border)] bg-[var(--surface)] px-4 lg:hidden">
          <div className="flex items-center gap-2 font-semibold text-sm">
            <Button variant="ghost" size="icon" onClick={() => setMobileMenu((m) => !m)} aria-label="Menu">
              {mobileMenu ? <X className="h-5 w-5" /> : <Menu className="h-5 w-5" />}
            </Button>
            AI Relay Gateway
          </div>
          <div className="flex items-center gap-1">
            <Button variant="ghost" size="icon" onClick={() => setDark((d) => !d)}>
              {dark ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
            </Button>
            <Button variant="ghost" size="icon" onClick={() => void handleSignOut()}>
              <LogOut className="h-4 w-4" />
            </Button>
          </div>
        </header>

        {mobileMenu && (
          <div className="border-b border-[var(--border)] bg-[var(--surface)] p-2 lg:hidden">
            <div className="grid grid-cols-2 gap-1">
              {NAV_ITEMS.map((item) => {
                const Icon = item.icon;
                return (
                  <button
                    key={item.id}
                    onClick={() => navigate(item.id)}
                    className={`flex items-center gap-2 rounded-lg px-3 py-2 text-xs font-medium ${
                      view === item.id
                        ? 'bg-[var(--accent)]/15 text-[var(--accent)]'
                        : 'text-[var(--muted)] hover:bg-[var(--surface-2)]'
                    }`}
                  >
                    <Icon className="h-3.5 w-3.5" />
                    {item.label}
                  </button>
                );
              })}
            </div>
          </div>
        )}

        <main className="mx-auto w-full max-w-7xl flex-1 p-4 sm:p-6 lg:p-8">
          {view === 'overview' && <OverviewPage liveTick={liveTick} />}
          {view === 'providers' && <ProvidersPage />}
          {view === 'keys' && <ApiKeysPage />}
          {view === 'gateway-keys' && <GatewayKeysPage />}
          {view === 'routes' && <RoutesPage />}
          {view === 'models' && <ModelsPricingPage />}
          {view === 'rules' && <ErrorRulesPage />}
          {view === 'logs' && <LogsPage liveLogs={liveLogs} sseConnected={sseConnected} />}
          {view === 'analytics' && <AnalyticsPage />}
          {view === 'health' && <HealthPage />}
          {view === 'settings' && <SettingsPage />}
          {view === 'backup' && <BackupPage />}
        </main>
      </div>
    </div>
  );
}
