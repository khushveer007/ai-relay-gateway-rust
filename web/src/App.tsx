import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Alert, Button as NativeButton, Drawer, FieldError, Form, Input, Label, Surface, TextField } from '@heroui/react';
import { LogOut, Menu, X } from 'lucide-react';
import { api, ApiError, setCsrfToken, setSessionGeneration, setUnauthorizedHandler, type LogRowDTO } from '@/lib/api';
import { useToast } from '@/components/ui';
import { ThemeCommand, type ThemeMode } from '@/components/console-ui';
import { hashForView, MOBILE_BOTTOM_IDS, NAV_GROUPS, NAV_ITEMS, readHashView, type ViewId } from '@/routes';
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

type AuthState = 'checking' | 'check-error' | 'signed-out' | 'signed-in';
type AuthNotice = 'expired' | 'signed-out' | null;
type DrawerOpener = 'header' | 'more' | null;

const legacyViews: readonly ViewId[] = ['health', 'settings', 'backup'];

function isSessionResponse(value: unknown): value is { ok: true; csrf_token: string } {
  if (!value || typeof value !== 'object') return false;
  const response = value as { ok?: unknown; csrf_token?: unknown };
  return response.ok === true && typeof response.csrf_token === 'string' && response.csrf_token.length > 0;
}

function isLogoutResponse(value: unknown): value is { ok: true } {
  return Boolean(value && typeof value === 'object' && (value as { ok?: unknown }).ok === true);
}

export default function App() {
  const { clear: clearNotifications } = useToast();
  const [authState, setAuthState] = useState<AuthState>('checking');
  const [authNotice, setAuthNotice] = useState<AuthNotice>(null);
  const [view, setView] = useState<ViewId>(() => readHashView());
  const [mobileMenu, setMobileMenu] = useState(false);
  const [themeMode, setThemeMode] = useState<ThemeMode>(() =>
    document.documentElement.dataset.theme === 'dark' ? 'dark' : 'light',
  );
  const [password, setPassword] = useState('');
  const [passwordError, setPasswordError] = useState('');
  const [loginError, setLoginError] = useState('');
  const [loggingIn, setLoggingIn] = useState(false);
  const [signingOut, setSigningOut] = useState(false);
  const [signOutError, setSignOutError] = useState('');
  const [liveLogs, setLiveLogs] = useState<LogRowDTO[]>([]);
  const [liveTick, setLiveTick] = useState(0);
  const [sseConnected, setSseConnected] = useState(false);
  const [sseEverConnected, setSseEverConnected] = useState(false);
  const generation = useRef(0);
  const requestInFlight = useRef(false);
  const passwordInput = useRef<HTMLInputElement>(null);
  const retrySessionButton = useRef<HTMLButtonElement>(null);
  const signInHeading = useRef<HTMLHeadingElement>(null);
  const mainContent = useRef<HTMLElement>(null);
  const headerOpener = useRef<HTMLButtonElement>(null);
  const moreOpener = useRef<HTMLButtonElement>(null);
  const drawerOpener = useRef<HTMLElement | null>(null);
  const drawerOpenerKind = useRef<DrawerOpener>(null);
  const focusMainAfterDrawer = useRef(false);

  const setAuth = useCallback((next: AuthState) => {
    generation.current += 1;
    setSessionGeneration(generation.current);
    setAuthState(next);
    if (next !== 'signed-in') {
      clearNotifications();
      setCsrfToken('');
      setLiveLogs([]);
      setLiveTick(0);
      setSseConnected(false);
      setSseEverConnected(false);
      setMobileMenu(false);
      setSigningOut(false);
    }
  }, [clearNotifications]);

  const applyTheme = useCallback((mode: ThemeMode, persist: boolean) => {
    const root = document.documentElement;
    root.dataset.theme = mode;
    root.classList.toggle('dark', mode === 'dark');
    root.classList.toggle('light', mode === 'light');
    setThemeMode(mode);
    if (persist) {
      try {
        window.localStorage.setItem('gw_theme', mode);
      } catch {
        // Theme switching remains available for the current page view.
      }
    }
  }, []);

  const toggleTheme = () => applyTheme(themeMode === 'dark' ? 'light' : 'dark', true);

  useEffect(() => {
    setSessionGeneration(generation.current);
    const onHashChange = () => {
      const next = readHashView();
      if (next === view) return;
      if (mobileMenu) focusMainAfterDrawer.current = true;
      setView(next);
      setMobileMenu(false);
    };
    window.addEventListener('hashchange', onHashChange);
    return () => window.removeEventListener('hashchange', onHashChange);
  }, [mobileMenu, view]);

  useEffect(() => {
    const current = NAV_ITEMS.find((item) => item.id === view);
    document.title = current ? `${current.label} · AI Relay Gateway` : 'AI Relay Gateway';
  }, [view]);

  useEffect(() => {
    if (!mobileMenu) return;
    const closeAtDesktopWidth = () => {
      if (window.innerWidth < 1024) return;
      focusMainAfterDrawer.current = false;
      setMobileMenu(false);
      const observer = new MutationObserver(() => {
        if (!document.querySelector('[data-slot="drawer-backdrop"]')) {
          observer.disconnect();
          document.querySelector<HTMLElement>('aside[aria-label="Primary navigation"] a[aria-current="page"]')?.focus({ preventScroll: true });
        }
      });
      observer.observe(document.body, { childList: true, subtree: true });
    };
    window.addEventListener('resize', closeAtDesktopWidth);
    closeAtDesktopWidth();
    return () => window.removeEventListener('resize', closeAtDesktopWidth);
  }, [mobileMenu]);

  useLayoutEffect(() => {
    if (authState === 'signed-in' && authNotice) {
      mainContent.current?.focus({ preventScroll: true });
      return;
    }
    if (authState === 'signed-out' && authNotice) {
      signInHeading.current?.focus({ preventScroll: true });
      return;
    }
    if (authState === 'signed-out' && !loginError) passwordInput.current?.focus({ preventScroll: true });
    if (authState === 'check-error') retrySessionButton.current?.focus({ preventScroll: true });
  }, [authNotice, authState, loginError]);

  useLayoutEffect(() => {
    if (!mobileMenu) return;
    const focusCloseButton = () => {
      const closeButton = document.querySelector<HTMLButtonElement>(
        '[data-slot="drawer-backdrop"] button[aria-label="Close all pages"]',
      );
      if (!closeButton) return false;
      closeButton.focus({ preventScroll: true });
      return true;
    };
    const focusFrame = window.requestAnimationFrame(() => focusCloseButton());
    const observer = new MutationObserver(() => {
      if (document.querySelector('[data-slot="drawer-backdrop"] button[aria-label="Close all pages"]')) {
        window.requestAnimationFrame(() => {
          if (focusCloseButton()) observer.disconnect();
        });
      }
    });
    observer.observe(document.body, { childList: true, subtree: true });
    return () => {
      window.cancelAnimationFrame(focusFrame);
      observer.disconnect();
    };
  }, [mobileMenu]);

  useEffect(() => {
    if (authState !== 'signed-in') return;
    const shouldFocusMain = focusMainAfterDrawer.current;
    focusMainAfterDrawer.current = false;
    const focusDestination = () => {
      window.scrollTo({ top: 0, behavior: 'instant' });
      mainContent.current?.focus({ preventScroll: true });
    };

    if (shouldFocusMain) {
      const observer = new MutationObserver(() => {
        if (!document.querySelector('[data-slot="drawer-backdrop"]')) {
          observer.disconnect();
          focusDestination();
        }
      });
      observer.observe(document.body, { childList: true, subtree: true });
      return () => observer.disconnect();
    }
    focusDestination();
  }, [authState, view]);

  useEffect(() => {
    let active = true;
    const checkSession = async () => {
      setAuthState('checking');
      try {
        const response: unknown = await api.get('/session');
        if (!active) return;
        if (!isSessionResponse(response)) throw new Error('Invalid session response');
        setCsrfToken(response.csrf_token);
        setAuth('signed-in');
      } catch (error) {
        if (!active) return;
        setCsrfToken('');
        if (error instanceof ApiError && error.status === 401) {
          setAuthNotice(null);
          setAuthState('signed-out');
          return;
        }
        setAuthState('check-error');
      }
    };
    void checkSession();
    return () => {
      active = false;
    };
  }, [setAuth]);

  useEffect(() => {
    if (authState !== 'signed-in') return;
    const activeGeneration = generation.current;
    const eventSource = new EventSource('/api/admin/events', { withCredentials: true });
    eventSource.onopen = () => {
      if (generation.current !== activeGeneration) return;
      setSseConnected(true);
      setSseEverConnected(true);
    };
    eventSource.onerror = () => {
      if (generation.current !== activeGeneration) return;
      setSseConnected(false);
    };
    eventSource.addEventListener('request_log', (event) => {
      if (generation.current !== activeGeneration) return;
      try {
        const envelope: unknown = JSON.parse((event as MessageEvent).data);
        if (!envelope || typeof envelope !== 'object') return;
        const payload = (envelope as { payload?: unknown }).payload;
        if (!payload || typeof payload !== 'object' || !('ts' in payload)) return;
        setLiveLogs((previous) => [payload as LogRowDTO, ...previous].slice(0, 100));
        setLiveTick((previous) => previous + 1);
      } catch {
        // Malformed events do not replace current live state.
      }
    });
    eventSource.addEventListener('key_status', () => {
      if (generation.current === activeGeneration) setLiveTick((previous) => previous + 1);
    });
    return () => {
      eventSource.close();
      if (generation.current === activeGeneration) setSseConnected(false);
    };
  }, [authState]);

  useEffect(() => {
    if (authState !== 'signed-in') return;
    const activeGeneration = generation.current;
    const unregister = setUnauthorizedHandler(() => {
      if (generation.current !== activeGeneration) return;
      setAuthNotice('expired');
      setPassword('');
      setLoginError('');
      setAuth('signed-out');
    }, activeGeneration);
    return unregister;
  }, [authState, setAuth]);

  const retrySession = async () => {
    if (requestInFlight.current) return;
    requestInFlight.current = true;
    setAuthState('checking');
    try {
      const response: unknown = await api.get('/session');
      if (!isSessionResponse(response)) throw new Error('Invalid session response');
      setCsrfToken(response.csrf_token);
      setAuthNotice(null);
      setAuth('signed-in');
    } catch (error) {
      if (error instanceof ApiError && error.status === 401) {
        setAuthNotice(null);
        setAuthState('signed-out');
      } else {
        setAuthState('check-error');
      }
    } finally {
      requestInFlight.current = false;
    }
  };

  const handleLogin = async (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (requestInFlight.current || loggingIn) return;
    if (password.length === 0) {
      setPasswordError('Enter your admin password.');
      setLoginError('');
      passwordInput.current?.focus();
      return;
    }
    requestInFlight.current = true;
    setLoggingIn(true);
    setPasswordError('');
    setLoginError('');
    try {
      const response: unknown = await api.post('/login', { password });
      if (!isSessionResponse(response)) throw new Error('Invalid login response');
      setCsrfToken(response.csrf_token);
      setPassword('');
      setAuthNotice(null);
      setAuth('signed-in');
    } catch (error) {
      if (error instanceof ApiError && error.status === 401) {
        setPassword('');
        setPasswordError('Incorrect admin password. Try again.');
        setLoginError('');
        passwordInput.current?.focus();
      } else if (error instanceof ApiError && error.status === 429) {
        setLoginError('Too many sign-in attempts. Wait a moment, then try again.');
      } else {
        setLoginError("Couldn't sign in. Check that the gateway is running, then try again.");
      }
    } finally {
      requestInFlight.current = false;
      setLoggingIn(false);
    }
  };

  const handleSignOut = async () => {
    if (requestInFlight.current || signingOut) return;
    const activeGeneration = generation.current;
    requestInFlight.current = true;
    setSigningOut(true);
    setSignOutError('');
    try {
      const response: unknown = await api.post('/logout');
      if (generation.current !== activeGeneration) return;
      if (!isLogoutResponse(response)) throw new Error('Invalid logout response');
      setCsrfToken('');
      setPassword('');
      setAuthNotice('signed-out');
      setAuth('signed-out');
    } catch {
      if (generation.current === activeGeneration) {
        setSigningOut(false);
        setSignOutError("Couldn't sign out. Check the connection, then try again.");
      }
    } finally {
      requestInFlight.current = false;
    }
  };

  const openDrawer = (kind: Exclude<DrawerOpener, null>, opener: HTMLElement | null) => {
    if (!opener) return;
    drawerOpener.current = opener;
    drawerOpenerKind.current = kind;
    focusMainAfterDrawer.current = false;
    setMobileMenu(true);
  };

  const restoreDrawerFocus = () => {
    if (focusMainAfterDrawer.current) return;
    const opener = drawerOpener.current;
    if (opener?.isConnected && opener.getClientRects().length > 0) {
      opener.focus({ preventScroll: true });
      return;
    }
    if (drawerOpenerKind.current === 'more') {
      document.querySelector<HTMLElement>('a[aria-current="page"]')?.focus({ preventScroll: true });
      return;
    }
    mainContent.current?.focus({ preventScroll: true });
  };

  const selectRoute = (event: React.MouseEvent<HTMLAnchorElement>, id: ViewId) => {
    if (event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    setMobileMenu(false);
    const isCurrent = id === view;
    if (mobileMenu && !isCurrent) focusMainAfterDrawer.current = true;
    if (!isCurrent) return;
    event.preventDefault();
    if (mobileMenu) restoreDrawerFocus();
  };

  const handleDrawerChange = (open: boolean) => {
    setMobileMenu(open);
    if (!open) {
      const observer = new MutationObserver(() => {
        if (!document.querySelector('[data-slot="drawer-backdrop"]')) {
          observer.disconnect();
          restoreDrawerFocus();
        }
      });
      observer.observe(document.body, { childList: true, subtree: true });
    }
  };

  if (authState === 'checking' || authState === 'check-error') {
    return (
      <main className="flex min-h-dvh items-center justify-center bg-background p-4 text-foreground">
        <Surface className="w-full max-w-sm space-y-4 rounded-2xl p-6 shadow-surface">
          <h1 className="text-base font-semibold">AI Relay Gateway</h1>
          {authState === 'checking' ? (
            <p role="status" aria-live="polite" className="text-sm text-muted">Checking your session...</p>
          ) : (
            <Alert role="alert" status="danger">
              <Alert.Indicator />
              <Alert.Content>
                <Alert.Title>Couldn't check your session.</Alert.Title>
                <Alert.Description>Check that the gateway is running, then retry.</Alert.Description>
              </Alert.Content>
            </Alert>
          )}
          {authState === 'check-error' ? (
            <NativeButton ref={retrySessionButton} onPress={() => void retrySession()}>Retry session check</NativeButton>
          ) : null}
        </Surface>
      </main>
    );
  }

  if (authState === 'signed-out') {
    return (
      <main className="flex min-h-dvh items-center justify-center bg-background p-4 text-foreground">
        <Surface className="w-full max-w-sm rounded-2xl p-6 shadow-surface">
          <div className="mb-5 flex items-center justify-between gap-3">
            <div className="flex min-w-0 items-center gap-3">
              <img src="/favicon.svg" alt="AI Relay Gateway" className="size-10 shrink-0 rounded-xl" />
              <div className="min-w-0">
                <h1 ref={signInHeading} tabIndex={-1} className="text-base font-semibold">AI Relay Gateway</h1>
                <p className="text-xs text-muted">Admin console</p>
              </div>
            </div>
            <ThemeCommand mode={themeMode} onToggle={toggleTheme} />
          </div>
          {authNotice === 'expired' ? <Alert status="warning" className="mb-4"><Alert.Indicator /><Alert.Content><Alert.Title>Your session expired. Sign in again to continue.</Alert.Title></Alert.Content></Alert> : null}
          {authNotice === 'signed-out' ? <p role="status" aria-live="polite" className="mb-4 text-sm text-muted">Signed out.</p> : null}
          <Form validationBehavior="aria" onSubmit={handleLogin} className="space-y-4">
            <p className="text-sm text-muted">Enter your admin password to sign in.</p>
            <TextField
              className="min-w-0"
              isInvalid={Boolean(passwordError)}
              isReadOnly={loggingIn}
              isRequired
              onChange={(next) => {
                setPassword(next);
                if (passwordError) setPasswordError('');
                if (loginError) setLoginError('');
              }}
              validate={(value) => value.length === 0 ? 'Enter your admin password.' : null}
              type="password"
              value={password}
            >
              <Label>Admin password</Label>
              <Input ref={passwordInput} autoComplete="current-password" className="w-full" />
              <FieldError>{passwordError || undefined}</FieldError>
            </TextField>
            {loginError ? <Alert role="alert" status="danger"><Alert.Indicator /><Alert.Content><Alert.Title>{loginError}</Alert.Title></Alert.Content></Alert> : null}
            <NativeButton type="submit" className="w-full text-[color:var(--eclipse)]" isDisabled={loggingIn} isPending={loggingIn}>
              {loggingIn ? 'Signing in...' : 'Sign in to console'}
            </NativeButton>
          </Form>
        </Surface>
      </main>
    );
  }

  const currentNav = NAV_ITEMS.find((item) => item.id === view)!;
  const Status = () => (
    <span className="inline-flex flex-wrap items-center gap-2 text-xs text-muted" aria-live="polite">
      <span aria-hidden="true" className={`size-2 shrink-0 rounded-full ${sseConnected ? 'bg-success' : sseEverConnected ? 'bg-warning' : 'bg-default'}`} />
      {sseConnected ? 'Live' : sseEverConnected ? 'Reconnecting' : 'Connecting to live updates...'}
    </span>
  );
  const routeLinks = (className = '') => NAV_GROUPS.map((group) => (
    <div key={group.label} className="space-y-1">
      <p className="px-3 py-2 text-xs font-medium text-muted">{group.label}</p>
      {group.items.map((item) => {
        const Icon = item.icon;
        const active = view === item.id;
        return (
          <a
            key={item.id}
            href={hashForView(item.id)}
            aria-current={active ? 'page' : undefined}
            onClick={(event) => selectRoute(event, item.id)}
          className={`flex min-h-10 min-w-0 items-center gap-3 rounded-lg border-l-2 px-3 text-sm transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent ${className} ${active ? 'border-accent bg-default font-semibold text-foreground' : 'border-transparent text-muted hover:bg-surface-secondary hover:text-foreground'}`}
          >
            <Icon aria-hidden="true" className="size-4 shrink-0" />
            <span className="min-w-0 break-words">{item.label}</span>
          </a>
        );
      })}
    </div>
  ));

  return (
    <div className="flex min-h-dvh min-w-0 bg-background text-foreground">
      <a
        href="#main-content"
        onClick={(event) => {
          event.preventDefault();
          mainContent.current?.focus({ preventScroll: true });
        }}
        className="sr-only focus:not-sr-only focus:fixed focus:left-4 focus:top-4 focus:z-50 focus:rounded-lg focus:bg-accent focus:px-4 focus:py-2 focus:text-sm focus:font-medium focus:text-[color:var(--eclipse)]"
      >
        Skip to main content
      </a>

      <aside aria-label="Primary navigation" className="hidden w-60 shrink-0 border-r border-border bg-surface text-surface-foreground lg:flex lg:flex-col">
        <div className="flex min-h-14 items-center justify-between gap-3 border-b border-border px-4 py-2">
          <div className="flex min-w-0 items-center gap-2.5 text-sm font-semibold">
            <img src="/favicon.svg" alt="" className="size-6 shrink-0 rounded-md" />
            <span className="break-words">AI Relay Gateway</span>
          </div>
          <ThemeCommand mode={themeMode} onToggle={toggleTheme} />
        </div>
        <nav aria-label="Pages" className="min-h-0 flex-1 space-y-4 overflow-y-auto p-3">{routeLinks()}</nav>
        <div className="space-y-3 border-t border-border p-3">
          <Status />
          {signOutError ? <Alert role="alert" status="danger"><Alert.Indicator /><Alert.Content><Alert.Title>{signOutError}</Alert.Title></Alert.Content></Alert> : null}
          <NativeButton variant="outline" className="w-full justify-start" isDisabled={signingOut} isPending={signingOut} onPress={() => void handleSignOut()}>
            <LogOut aria-hidden="true" className="size-4" />{signingOut ? 'Signing out...' : 'Sign out'}
          </NativeButton>
        </div>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        <header className="sticky top-0 z-30 flex min-h-14 items-center justify-between gap-2 border-b border-border bg-surface px-3 py-2 text-surface-foreground lg:hidden">
          <div className="flex min-w-0 items-center gap-2">
            <NativeButton ref={headerOpener} variant="tertiary" isIconOnly aria-label="Open all pages" aria-expanded={mobileMenu} onPress={() => openDrawer('header', headerOpener.current)}>
              <Menu aria-hidden="true" className="size-5" />
            </NativeButton>
            <img src="/favicon.svg" alt="" className="size-6 shrink-0 rounded-md" />
            <div className="min-w-0">
              <p className="break-words text-sm font-semibold">{currentNav.label}</p>
              <Status />
            </div>
          </div>
          <div className="flex shrink-0 items-center gap-1">
            <ThemeCommand mode={themeMode} onToggle={toggleTheme} />
            <NativeButton variant="tertiary" isIconOnly aria-label="Sign out" isDisabled={signingOut} onPress={() => void handleSignOut()}>
              <LogOut aria-hidden="true" className="size-4" />
            </NativeButton>
          </div>
        </header>

        <main ref={mainContent} id="main-content" tabIndex={-1} aria-label={currentNav.label} className="mx-auto w-full max-w-7xl min-w-0 flex-1 p-4 pb-24 focus-visible:outline-none sm:p-6 sm:pb-24 lg:p-8 lg:pb-8">
          {signingOut ? <p role="status" aria-live="polite" className="mb-4 text-sm text-muted">Signing out...</p> : null}
          {signOutError ? <Alert role="alert" status="danger" className="mb-4 lg:hidden"><Alert.Indicator /><Alert.Content><Alert.Title>{signOutError}</Alert.Title></Alert.Content><NativeButton onPress={() => void handleSignOut()} isDisabled={signingOut}>Retry sign out</NativeButton></Alert> : null}
          {view === 'providers' && <ProvidersPage />}
          {view === 'keys' && <ApiKeysPage />}
          {view === 'routes' && <RoutesPage />}
          {view === 'gateway-keys' && <GatewayKeysPage />}
          {view === 'models' && <ModelsPricingPage />}
          {view === 'rules' && <ErrorRulesPage />}
          {view === 'overview' && <OverviewPage liveTick={liveTick} />}
          {view === 'analytics' && <AnalyticsPage />}
          {view === 'logs' && (
            <LogsPage liveLogs={liveLogs} sseConnected={sseConnected} sseEverConnected={sseEverConnected} />
          )}
          {legacyViews.includes(view) ? (
            <div className="legacy-view min-w-0">
              {view === 'health' && <HealthPage />}
              {view === 'settings' && <SettingsPage />}
              {view === 'backup' && <BackupPage />}
            </div>
          ) : null}
        </main>

        <nav aria-label="Mobile quick navigation" className="fixed inset-x-0 bottom-0 z-30 border-t border-border bg-surface pb-safe text-surface-foreground lg:hidden">
          <div className="grid grid-cols-5 gap-1 px-1 pt-1">
            {MOBILE_BOTTOM_IDS.map((id) => {
              const item = NAV_ITEMS.find((candidate) => candidate.id === id)!;
              const Icon = item.icon;
              return (
                <a key={id} href={hashForView(id)} aria-label={item.label} aria-current={view === id ? 'page' : undefined} onClick={(event) => selectRoute(event, id)} className={`flex min-h-12 min-w-0 flex-col items-center justify-center gap-0.5 rounded-lg px-0.5 text-center text-[11px] ${view === id ? 'border-t-2 border-accent bg-default font-semibold text-foreground' : 'text-muted'} focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent`}>
                  <Icon aria-hidden="true" className="size-4 shrink-0" /><span className="break-words">{item.shortLabel}</span>
                </a>
              );
            })}
            <NativeButton ref={moreOpener} variant="tertiary" aria-label="More pages" aria-expanded={mobileMenu} onPress={() => openDrawer('more', moreOpener.current)} className={`min-h-12 w-full min-w-0 flex-col gap-0.5 px-0.5 text-[11px] text-foreground ${!MOBILE_BOTTOM_IDS.includes(view) ? 'border-t-2 border-accent bg-default font-semibold' : ''}`}>
              <Menu aria-hidden="true" className="size-4" /><span>More</span>
            </NativeButton>
          </div>
        </nav>
      </div>

      <Drawer.Root>
        <Drawer.Backdrop isOpen={mobileMenu} onOpenChange={handleDrawerChange} isDismissable>
          <Drawer.Content placement="left" className="h-dvh w-[288px] max-w-[calc(100vw-16px)] bg-surface text-surface-foreground">
            <Drawer.Dialog aria-label="All pages" className="flex h-full min-h-0 flex-col">
              <Drawer.Header className="flex min-h-14 items-center justify-between border-b border-border px-4 py-2">
                <Drawer.Heading>All pages</Drawer.Heading>
                <Drawer.CloseTrigger autoFocus aria-label="Close all pages"><X aria-hidden="true" className="size-5" /></Drawer.CloseTrigger>
              </Drawer.Header>
              <Drawer.Body className="min-h-0 flex-1 space-y-4 overflow-y-auto p-3">{routeLinks()}</Drawer.Body>
              <Drawer.Footer className="flex-col items-stretch gap-3 border-t border-border p-3 pb-safe">
                <Status />
                {signOutError ? <Alert role="alert" status="danger"><Alert.Indicator /><Alert.Content><Alert.Title>{signOutError}</Alert.Title></Alert.Content></Alert> : null}
                <NativeButton variant="outline" className="w-full justify-start" isDisabled={signingOut} isPending={signingOut} onPress={() => void handleSignOut()}>
                  <LogOut aria-hidden="true" className="size-4" />{signingOut ? 'Signing out...' : 'Sign out'}
                </NativeButton>
              </Drawer.Footer>
            </Drawer.Dialog>
          </Drawer.Content>
        </Drawer.Backdrop>
      </Drawer.Root>
    </div>
  );
}
