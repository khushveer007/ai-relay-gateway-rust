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

const NAV_ITEMS: Array<{
  id: ViewId;
  label: string;
  shortLabel: string;
  icon: React.ComponentType<{ className?: string }>;
}> = [
  { id: 'overview', label: 'Overview', shortLabel: 'Home', icon: Activity },
  { id: 'analytics', label: 'Analytics & Cost', shortLabel: 'Cost', icon: BarChart3 },
  { id: 'providers', label: 'Providers', shortLabel: 'Providers', icon: Server },
  { id: 'keys', label: 'API Keys', shortLabel: 'API Keys', icon: KeyRound },
  { id: 'gateway-keys', label: 'Gateway Keys', shortLabel: 'GW Keys', icon: Key },
  { id: 'routes', label: 'Routes', shortLabel: 'Routes', icon: GitBranch },
  { id: 'models', label: 'Models & Pricing', shortLabel: 'Pricing', icon: Box },
  { id: 'rules', label: 'Error Rules', shortLabel: 'Rules', icon: ShieldAlert },
  { id: 'logs', label: 'Live Logs', shortLabel: 'Logs', icon: ScrollText },
  { id: 'health', label: 'Provider Health', shortLabel: 'Health', icon: HeartPulse },
  { id: 'settings', label: 'Settings', shortLabel: 'Settings', icon: Settings },
  { id: 'backup', label: 'Backup & Restore', shortLabel: 'Backup', icon: Database },
];

const MOBILE_BOTTOM_IDS: ViewId[] = ['overview', 'analytics', 'providers', 'logs'];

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
    if (!mobileMenu) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setMobileMenu(false);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [mobileMenu]);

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
    window.scrollTo({ top: 0, behavior: 'smooth' });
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
    setMobileMenu(false);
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
            <div className="flex items-center gap-3">
              <img src="/favicon.svg" alt="AI Relay Gateway" className="h-10 w-10 rounded-xl shadow-xs" />
              <div>
                <h1 className="text-base font-semibold">AI Relay Gateway</h1>
                <p className="text-xs text-[var(--muted)]">Admin Console</p>
              </div>
            </div>
            <Button variant="ghost" size="icon" onClick={() => setDark((d) => !d)} aria-label="Toggle color theme">
              {dark ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
            </Button>
          </div>
          <form onSubmit={handleLogin} className="space-y-4">
            <div className="space-y-1.5">
              <label htmlFor="admin-password" className="text-sm font-medium">
                Admin Password
              </label>
              <Input
                id="admin-password"
                type="password"
                autoComplete="current-password"
                required
                autoFocus
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                placeholder="Enter admin password"
              />
            </div>
            {loginError && (
              <div role="alert" className="rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-500">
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

  const currentNav = NAV_ITEMS.find((n) => n.id === view);

  return (
    <div className="flex min-h-dvh overflow-x-hidden">
      <a
        href="#main-content"
        className="sr-only focus:not-sr-only focus:fixed focus:left-4 focus:top-4 focus:z-50 focus:rounded-lg focus:bg-[var(--accent)] focus:px-4 focus:py-2 focus:text-sm focus:font-medium focus:text-white"
      >
        Skip to main content
      </a>

      {/* Desktop Sidebar */}
      <aside
        aria-label="Primary navigation"
        className="hidden w-60 shrink-0 border-r border-[var(--border)] bg-[var(--surface)] lg:flex lg:flex-col"
      >
        <div className="flex h-14 items-center justify-between border-b border-[var(--border)] px-4">
          <div className="flex items-center gap-2.5 font-semibold text-sm">
            <img src="/favicon.svg" alt="" className="h-6 w-6 rounded-md" />
            <span>AI Relay Gateway</span>
          </div>
          <Button variant="ghost" size="icon" onClick={() => setDark((d) => !d)} aria-label="Toggle color theme">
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
                aria-current={active ? 'page' : undefined}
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

      {/* Main Column */}
      <div className="flex min-w-0 flex-1 flex-col">
        {/* Sticky Mobile Top Header */}
        <header className="sticky top-0 z-30 flex h-14 items-center justify-between border-b border-[var(--border)] bg-[var(--surface)]/95 px-3 backdrop-blur-md lg:hidden">
          <div className="flex items-center gap-2.5 min-w-0">
            <Button
              variant="ghost"
              size="icon"
              onClick={() => setMobileMenu(true)}
              aria-label="Open navigation menu"
              aria-expanded={mobileMenu}
            >
              <Menu className="h-5 w-5" />
            </Button>
            <img src="/favicon.svg" alt="" className="h-6 w-6 rounded-md shrink-0" />
            <div className="min-w-0">
              <div className="truncate text-sm font-semibold leading-tight">
                {currentNav?.label ?? 'AI Relay Gateway'}
              </div>
              <div className="flex items-center gap-1 text-[10px] text-[var(--muted)]">
                <span
                  className={`inline-block h-1.5 w-1.5 rounded-full ${
                    sseConnected ? 'bg-emerald-500' : 'bg-amber-500'
                  }`}
                />
                {sseConnected ? 'Live' : 'Reconnecting'}
              </div>
            </div>
          </div>
          <div className="flex items-center gap-1">
            <Button variant="ghost" size="icon" onClick={() => setDark((d) => !d)} aria-label="Toggle color theme">
              {dark ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
            </Button>
            <Button variant="ghost" size="icon" onClick={() => void handleSignOut()} aria-label="Sign out">
              <LogOut className="h-4 w-4" />
            </Button>
          </div>
        </header>

        {/* Slide-Over Mobile Navigation Drawer */}
        {mobileMenu && (
          <div
            className="fixed inset-0 z-50 flex bg-black/60 backdrop-blur-xs lg:hidden"
            onClick={(e) => {
              if (e.target === e.currentTarget) setMobileMenu(false);
            }}
          >
            <aside
              role="dialog"
              aria-modal="true"
              aria-label="Navigation menu"
              className="flex h-full w-72 max-w-[82vw] flex-col border-r border-[var(--border)] bg-[var(--surface)] shadow-2xl"
            >
              <div className="flex h-14 items-center justify-between border-b border-[var(--border)] px-4">
                <div className="flex items-center gap-2.5 font-semibold text-sm">
                  <img src="/favicon.svg" alt="" className="h-6 w-6 rounded-md" />
                  AI Relay Gateway
                </div>
                <Button variant="ghost" size="icon" onClick={() => setMobileMenu(false)} aria-label="Close navigation menu">
                  <X className="h-5 w-5" />
                </Button>
              </div>
              <nav className="flex-1 space-y-1 overflow-y-auto p-3">
                {NAV_ITEMS.map((item) => {
                  const Icon = item.icon;
                  const active = view === item.id;
                  return (
                    <button
                      key={item.id}
                      onClick={() => navigate(item.id)}
                      aria-current={active ? 'page' : undefined}
                      className={`flex min-h-11 w-full items-center gap-3 rounded-xl px-3.5 py-2.5 text-sm font-medium transition-colors cursor-pointer ${
                        active
                          ? 'bg-[var(--accent)]/15 text-[var(--accent)]'
                          : 'text-[var(--muted)] hover:bg-[var(--surface-2)] hover:text-[var(--fg)]'
                      }`}
                    >
                      <Icon className="h-4 w-4 shrink-0" />
                      {item.label}
                    </button>
                  );
                })}
              </nav>
              <div className="border-t border-[var(--border)] p-3 pb-safe">
                <Button variant="outline" className="w-full justify-start" onClick={() => void handleSignOut()}>
                  <LogOut className="h-4 w-4" />
                  Sign Out
                </Button>
              </div>
            </aside>
          </div>
        )}

        {/* Page Content */}
        <main
          id="main-content"
          className="mx-auto w-full max-w-7xl flex-1 p-3.5 pb-24 sm:p-6 sm:pb-24 lg:p-8 lg:pb-8"
        >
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

        {/* Sticky Mobile Bottom Tab Navigation */}
        <nav
          aria-label="Mobile quick navigation"
          className="fixed inset-x-0 bottom-0 z-30 border-t border-[var(--border)] bg-[var(--surface)]/95 backdrop-blur-md pb-safe lg:hidden"
        >
          <div className="grid grid-cols-5 px-1 pt-1">
            {MOBILE_BOTTOM_IDS.map((id) => {
              const item = NAV_ITEMS.find((n) => n.id === id)!;
              const Icon = item.icon;
              const active = view === id;
              return (
                <button
                  key={id}
                  onClick={() => navigate(id)}
                  aria-current={active ? 'page' : undefined}
                  className={`flex min-h-12 flex-col items-center justify-center gap-0.5 rounded-lg text-[11px] font-medium transition-colors ${
                    active ? 'text-[var(--accent)]' : 'text-[var(--muted)]'
                  }`}
                >
                  <Icon className="h-4 w-4" />
                  <span>{item.shortLabel}</span>
                </button>
              );
            })}
            <button
              onClick={() => setMobileMenu(true)}
              aria-label="Open all pages"
              className={`flex min-h-12 flex-col items-center justify-center gap-0.5 rounded-lg text-[11px] font-medium transition-colors ${
                !MOBILE_BOTTOM_IDS.includes(view) ? 'text-[var(--accent)]' : 'text-[var(--muted)]'
              }`}
            >
              <Menu className="h-4 w-4" />
              <span>More</span>
            </button>
          </div>
        </nav>
      </div>
    </div>
  );
}
