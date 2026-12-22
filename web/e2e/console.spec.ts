import { readFileSync } from 'node:fs';
import { randomBytes } from 'node:crypto';
import { createServer } from 'node:http';
import { test, expect, type Locator, type Page, type Browser } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import type { ErrorRuleDTO, GatewayKeyDTO, LogRowDTO, PriceDTO, ProviderDTO, ProviderKeyDTO, RouteDTO, SettingsDTO } from '../src/lib/api';

const PW = process.env.ADMIN_PASSWORD!;
const OUT = 'e2e-results/shots';

// The 12 views come from the real NAV_GROUPS ids; a mismatch hard-fails.
const routesSrc = readFileSync(new URL('../src/routes.tsx', import.meta.url), 'utf8');
const navBlock = routesSrc.slice(routesSrc.indexOf('NAV_GROUPS'), routesSrc.indexOf('NAV_ITEMS'));
const VIEWS = [...navBlock.matchAll(/id: '([a-z-]+)'/g)].map((m) => m[1]);
test('route count is 12', () => expect(VIEWS).toHaveLength(12));

const TITLES: Record<string, RegExp> = {
  overview: /^Overview$/, analytics: /^Analytics & Cost$/, logs: /^Live request logs$/, health: /^Provider health$/,
  providers: /^Providers$/, keys: /^API Keys$/, 'gateway-keys': /^Gateway Keys$/, routes: /^Routing & Failover Chains$/,
  models: /^Models & Pricing$/, rules: /^Error Rules$/, settings: /^Settings$/, backup: /^Backup & Restore$/,
};
const PRIMARY_ACTIONS: Record<string, string> = {
  overview: 'Refresh overview', analytics: 'Refresh analytics', logs: 'Refresh logs', health: 'Refresh health',
  providers: 'Add Provider', keys: 'Add Keys', 'gateway-keys': 'Create Gateway Key', routes: 'Add Route',
  models: 'Refresh models', rules: 'Add Rule', settings: 'Save settings', backup: 'Download SQLite backup',
};
// The initial view includes any defaults the gateway creates during migration.
const LISTS = {
  providers: { path: '/providers', initial: /No providers yet/, loading: /Loading Providers/i },
  keys: { path: '/keys', initial: /No API keys yet/, loading: /Loading API keys/i },
  'gateway-keys': { path: '/gateway-keys', initial: /No gateway keys created yet/, loading: /Loading Gateway keys/i },
  routes: { path: '/routes', initial: /No providers attached/, loading: /Loading routes/i },
  rules: { path: '/rules', initial: /HTTP 402 Payment Required/, loading: /Loading Error rules/i },
  models: { path: '/prices/models', initial: /No models discovered yet/, loading: /Loading Models/i },
  logs: { path: '/logs', initial: /No request logs recorded/, loading: /Loading request logs/i },
  settings: { path: '/settings', initial: /Maximum failover attempts/, loading: /Loading runtime settings/i },
  health: { path: '/health', initial: /No providers configured/, loading: /Loading provider health/i },
};
const WIDTHS = [320, 768, 1440];
const THEMES = ['light', 'dark'] as const;
const AXE_TAGS = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'];
type Scope = Page | Locator;
type Name = string | RegExp;
const button = (within: Scope, name: Name) => within.getByRole('button', { name });
const exactButton = (within: Scope, name: Name) => within.getByRole('button', { name, exact: true });
const click = (within: Scope, name: Name) => button(within, name).click();
const clickExact = (within: Scope, name: Name) => exactButton(within, name).click();
const rowWith = (page: Page, hasText: Name) => page.getByRole('row').filter({ hasText });
const visible = (target: Locator) => expect(target).toBeVisible();
const shows = (within: Scope, text: Name) => visible(within.getByText(text));
const showsExactly = (within: Scope, text: Name) => visible(within.getByText(text, { exact: true }));
const getDialog = (page: Page, name: string) => page.getByRole('dialog', { name });
const fill = (within: Scope, label: string, value: string) => within.getByLabel(label).fill(value);
const fillExact = (within: Scope, label: string, value: string) => within.getByLabel(label, { exact: true }).fill(value);
const setTheme = (page: Page, theme: string) => page.addInitScript((t) => localStorage.setItem('gw_theme', t), theme);
async function submit(dialog: Locator, label: string, exact = false) {
  await (exact ? clickExact : click)(dialog, label); await expect(dialog).toBeHidden();
}
async function signIn(page: Page, view?: string) {
  await page.goto('/'); await page.locator('input[type="password"]').fill(PW);
  await click(page, 'Sign in to console');
  await expect(page.locator('aside[aria-label="Primary navigation"], [aria-label="Primary navigation"]').first()).toBeAttached();
  if (view) await page.goto('/#/' + view);
}
async function withAdmin(browser: Browser, baseURL: string | undefined, work: (page: Page) => Promise<void>) {
  const context = await browser.newContext({ baseURL });
  try {
    const page = await context.newPage();
    await signIn(page); await work(page);
  } finally { await context.close(); }
}
async function csrf(page: Page) { const r = await page.request.get('/api/admin/session'); return (await r.json()).csrf_token as string; }
async function seed(page: Page, name: string, url = 'http://127.0.0.1:9/v1') {
  const token = await csrf(page);
  const r = await page.request.post('/api/admin/providers', { headers: { 'x-csrf-token': token }, data: { name, base_url: url } });
  expect(r.status(), 'seed provider').toBeLessThan(300); return (await r.json()).id as number;
}

async function adminRead<T>(page: Page, path: string): Promise<T> {
  const response = await page.request.get('/api/admin' + path); expect(response.ok(), path).toBe(true);
  return response.json();
}

async function adminWrite(page: Page, path: string, data: object, method = 'POST') {
  const token = await csrf(page); const response = await page.request.fetch('/api/admin' + path, { method, headers: { 'x-csrf-token': token }, data });
  expect(response.ok(), `${method} ${path}`).toBe(true); return response.json();
}

const providers = async (page: Page) => (await adminRead<{ providers: ProviderDTO[] }>(page, '/providers')).providers;
const keys = async (page: Page) => (await adminRead<{ keys: ProviderKeyDTO[] }>(page, '/keys')).keys;
const clients = async (page: Page) => (await adminRead<{ keys: GatewayKeyDTO[] }>(page, '/gateway-keys')).keys;
const routes = async (page: Page) => (await adminRead<{ routes: RouteDTO[] }>(page, '/routes')).routes;
const priceFor = async (page: Page, model: string) => (await adminRead<{ prices: PriceDTO[] }>(page, '/prices')).prices.find((p) => p.model === model)!;
const logCount = async (page: Page, model: string) => (await adminRead<{ logs: LogRowDTO[] }>(page, '/logs?model=' + model)).logs.length;
const waitForAdmin = (page: Page, path: string) => page.waitForResponse((r) => new URL(r.url()).pathname === '/api/admin' + path);
function failRequest(page: Page, path: string, error: string, once = true) {
  return page.route('**/api/admin' + path, (r) => r.fulfill({ status: 500, contentType: 'application/json', body: JSON.stringify({ error }) }),
    once ? { times: 1 } : undefined);
}
async function download(page: Page, label: string) {
  const [file] = await Promise.all([page.waitForEvent('download'), click(page, label)]); return file;
}

// The live-log test uses strict request paths and counts each chat call. The configuration tests also exercise URL prefixes and balance reads.
async function mockUpstream(model?: string) {
  let chatCalls = 0; let status = 200;
  const server = createServer((request, response) => {
    response.setHeader('content-type', 'application/json');
    if (model) request.resume();
    const matches = (path: string) => model ? request.url?.split('?')[0].endsWith(path) : request.url === path;
    if (matches('/v1/models')) return response.end(JSON.stringify({ data: model ? [{ id: model }] : [] }));
    if (model && matches('/balance')) return response.end('{"credit":12.5}');
    if (!matches('/v1/chat/completions') || (!model && request.method !== 'POST')) return response.writeHead(404).end();
    if (!model) request.resume();
    chatCalls++;
    const tokens = model ? 2 : 1;
    response.statusCode = status;
    response.end(JSON.stringify(status === 200 ? {
      id: model ? 'chatcmpl-fixture' : 'chatcmpl-e2e', object: 'chat.completion', model,
      choices: [{ index: 0, message: { role: 'assistant', content: 'ok' }, finish_reason: 'stop' }],
      usage: { prompt_tokens: tokens, completion_tokens: 1, total_tokens: tokens + 1 },
    } : { error: { message: 'Controlled upstream failure' } }));
  });
  await new Promise<void>((resolve, reject) => { server.once('error', reject); server.listen(0, '127.0.0.1', resolve); });
  const address = server.address();
  if (!address || typeof address === 'string') throw new Error('mock upstream did not bind');
  return {
    calls: () => chatCalls, url: `http://127.0.0.1:${address.port}`, setStatus: (value: number) => { status = value; },
    close: () => new Promise<void>((resolve, reject) => server.close((error) => error ? reject(error) : resolve())),
  };
}

async function relayChat(page: Page, secret: string, model: string, content = 'Verification fixture') {
  return page.request.post('/v1/chat/completions', {
    headers: { authorization: `Bearer ${secret}` }, data: { model, messages: [{ role: 'user', content }] },
  });
}

async function choose(page: Page, label: string, option: string, within: Page | Locator = page) {
  await click(within, new RegExp(label + '$', 'i')); await page.getByRole('option', { name: option, exact: true }).click();
}

async function action(page: Page, name: string, item: string) {
  await clickExact(page, `More actions for ${name}`); await page.getByRole('menuitem', { name: item, exact: true }).click();
}
async function checkLayout(page: Page, view: string | null) {
  if (view) await visible(page.getByRole('heading', { name: TITLES[view] }).first());
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(overflow, 'horizontal overflow').toBeLessThanOrEqual(0);
}
async function axe(page: Page) {
  // React Aria's empty live announcer (role=log > role=img) has a dangling aria-labelledby; library internals, not console UI.
  const r = await new AxeBuilder({ page }).withTags(AXE_TAGS).exclude('[role="log"][aria-live] > [role="img"]').analyze();
  expect(r.violations.map((v) => `${v.id}: ${v.nodes.length}`)).toEqual([]);
}
const screenshot = (page: Page, file: string) => page.screenshot({
  path: `${OUT}/${file}.png`, fullPage: true, mask: [page.locator('code, pre, [data-secret], input[type="password"]')],
});
async function checkOverlay(page: Page) {
  await visible(page.locator('[role="dialog"]').first());
  // Mid-animation opacity causes false contrast failures.
  await page.waitForFunction(() => document.getAnimations().every((a) => a.playState !== 'running'));
  await axe(page);
}

// QA-01/02 matrix: 13 surfaces x 2 themes x 3 widths = 78 screenshots.
for (const theme of THEMES) for (const width of WIDTHS) {
  test.describe(`${theme} ${width}`, () => {
    test.use({ viewport: { width, height: 900 } });
    test('sign-in', async ({ page }) => {
      await setTheme(page, theme); await page.goto('/');
      await visible(page.getByRole('heading', { name: 'AI Relay Gateway' })); await visible(button(page, 'Sign in to console'));
      await checkLayout(page, null); await screenshot(page, `signin-${theme}-${width}`); await axe(page);
    });
    for (const view of VIEWS) test(view, async ({ page }) => {
      await setTheme(page, theme); await signIn(page, view);
      await page.waitForLoadState('networkidle').catch(() => {});
      await checkLayout(page, view); await visible(exactButton(page, PRIMARY_ACTIONS[view]));
      await screenshot(page, `${view}-${theme}-${width}`); await axe(page);
    });
  });
}

// QA-01 states at 320 and 1440.
for (const width of [320, 1440]) test.describe(`states ${width}`, () => {
  test.use({ viewport: { width, height: 900 } });
  for (const [view, { path, initial, loading }] of Object.entries(LISTS)) {
    const matchesList = (url: URL) => url.pathname === '/api/admin' + path;
    test(`${view} initial data`, async ({ page }) => {
      await signIn(page, view); await visible(page.getByText(initial).first());
      await checkLayout(page, view); await screenshot(page, `state-${view}-initial-${width}`);
    });
    test(`${view} loading`, async ({ page }) => {
      await signIn(page); const pending = Promise.withResolvers<void>();
      await page.route(matchesList, async (route) => { await pending.promise; await route.continue(); });
      try {
        await page.goto(`/#/${view}`); await expect(page.getByRole('status').filter({ hasText: loading }).first()).toBeAttached();
        await checkLayout(page, view); await screenshot(page, `state-${view}-loading-${width}`);
      } finally { pending.resolve(); }
      await visible(page.getByText(initial).first());
    });
    test(`${view} error`, async ({ page }) => {
      await signIn(page);
      await page.route(matchesList, (route) => route.fulfill({ status: 500, contentType: 'application/json', body: '{"error":"controlled failure"}' }));
      await page.goto(`/#/${view}`); await visible(page.getByRole('alert').first());
      await checkLayout(page, view); await screenshot(page, `state-${view}-error-${width}`);
    });
  }
});

// QA-02 overlays.
test.describe('overlays', () => {
  test('mobile drawer axe', async ({ page }) => {
    await page.setViewportSize({ width: 320, height: 800 }); await signIn(page);
    await button(page, /menu|more/i).first().click(); await checkOverlay(page);
  });
  test('provider dialog axe', async ({ page }) => { await signIn(page, 'providers'); await click(page, 'Add Provider'); await checkOverlay(page); });
});

// QA-03 automatable workflows.
test.describe('workflows', () => {
  test('sign-in rejected then accepted', async ({ page }) => {
    await page.goto('/'); await page.locator('input[type="password"]').fill('definitely-wrong');
    await click(page, 'Sign in to console'); await visible(page.locator('[data-slot="field-error"]').first());
    await signIn(page);
  });
  test('sign-in recovers from a failed session check and preserves the deep link', async ({ page }) => {
    await failRequest(page, '/session', 'controlled session check failure'); await page.goto('/#/routes');
    await click(page, 'Retry session check'); const form = button(page, 'Sign in to console');
    await form.click(); await showsExactly(page, 'Enter your admin password.');
    const login = Promise.withResolvers<void>();
    await page.route('**/api/admin/login', async (route) => { await login.promise; await route.continue(); }, { times: 1 });
    try {
      await fill(page, 'Admin password', PW);
      await page.getByLabel('Admin password').press('Enter'); await visible(button(page, 'Signing in...'));
    } finally { login.resolve(); }
    await visible(page.getByRole('heading', { name: TITLES.routes }));
    await page.reload(); await visible(page.getByRole('heading', { name: TITLES.routes }));
    await exactButton(page, 'Sign out').filter({ visible: true }).click(); await showsExactly(page, 'Signed out.');
  });
  test('native URL validation keeps input', async ({ page }) => {
    await signIn(page, 'providers'); await click(page, 'Add Provider');
    const dialog = page.locator('[role="dialog"]').first(); await dialog.getByLabel(/provider name/i).first().fill('e2e-bad-url');
    await dialog.getByLabel(/base url/i).first().fill('not a url'); await button(dialog, /save|create|add/i).last().click();
    // Native type=url validation displays a browser bubble without a DOM error or POST.
    await expect.poll(() => dialog.getByLabel(/base url/i).first().evaluate((e: HTMLInputElement) => e.validity.valid)).toBe(false);
    await expect(dialog.getByLabel(/base url/i).first()).toHaveValue('not a url');
  });
  test('destructive cancel sends zero writes, confirm deletes', async ({ page }) => {
    await signIn(page);
    const name = `e2e-del-${Date.now()}`; await seed(page, name);
    await page.goto('/#/providers'); const writes: string[] = [];
    page.on('request', (r) => { if (r.method() === 'DELETE') writes.push(r.url()); });
    const row = rowWith(page, name); await visible(row);
    const openDelete = async () => { await click(page, `More actions for ${name}`); await page.getByRole('menuitem', { name: 'Delete' }).click(); };
    await openDelete(); await click(page, 'Keep provider'); expect(writes).toHaveLength(0);
    await visible(row); await openDelete();
    await clickExact(page, 'Delete provider'); await expect.poll(() => writes.length).toBe(1); await expect(row).toHaveCount(0);
  });
  test('backup downloads and same-gateway restore preserve configuration on cancel', async ({ page }) => {
    await signIn(page, 'backup'); const sqlite = await download(page, 'Download SQLite backup');
    expect(sqlite.suggestedFilename()).toMatch(/\.sqlite$/); expect(readFileSync(await sqlite.path()).subarray(0, 16).toString()).toBe('SQLite format 3\0');
    const json = await download(page, 'Export encrypted JSON'); expect(json.suggestedFilename()).toMatch(/\.json$/);
    const bundle = readFileSync(await json.path()); expect(Number.isInteger(JSON.parse(bundle.toString()).version)).toBe(true);
    const fixture = 'e2e-after-export'; await seed(page, fixture);
    const fixtureExists = async () => {
      const response = await page.request.get('/api/admin/providers'); const { providers } = await response.json();
      return providers.some((provider: { name: string }) => provider.name === fixture);
    };
    const picker = page.getByLabel('Choose JSON bundle');
    const dialog = page.getByRole('alertdialog', { name: 'Restore configuration?' }); let writes = 0;
    page.on('request', (request) => {
      if (new URL(request.url()).pathname === '/api/admin/restore/config' && request.method() === 'POST') writes += 1;
    });
    await picker.setInputFiles({ name: 'invalid.json', mimeType: 'application/json', buffer: Buffer.from('{') });
    await shows(page, /Couldn't read this configuration JSON/);
    await picker.setInputFiles({ name: 'incomplete.json', mimeType: 'application/json', buffer: Buffer.from('{}') });
    await click(dialog, 'Restore configuration'); await shows(page, /gateway couldn't restore this bundle/);
    expect(await fixtureExists()).toBe(true);
    const file = { name: json.suggestedFilename(), mimeType: 'application/json', buffer: bundle };
    await picker.setInputFiles(file); await submit(dialog, 'Keep current configuration'); expect(writes).toBe(1);
    expect(await fixtureExists()).toBe(true); await picker.setInputFiles(file);
    await click(dialog, 'Restore configuration'); await shows(page, /Restored \d+ providers and \d+ routes/);
    expect(writes).toBe(2); expect(await fixtureExists()).toBe(false);
  });
  test('live events connect and reconnect', async ({ page }) => {
    // A finite SSE response closes the browser's first connection. Its retry reaches the gateway.
    await page.route('**/api/admin/events', (route) => route.fulfill({ contentType: 'text/event-stream', body: 'retry: 1000\n\n' }), { times: 1 });
    await signIn(page, 'logs'); const status = page.getByRole('main').getByRole('status').filter({ hasText: /Reconnecting|^Live$/ });
    await expect(status).toHaveText('Reconnecting to live updates…'); await expect(status).toHaveText('Live', { timeout: 10_000 });
  });
  test('session expiry returns the operator to sign-in', async ({ page }) => {
    await signIn(page); await page.context().clearCookies({ name: 'gw_session' });
    const unauthorized = page.waitForResponse((response) => new URL(response.url()).pathname === '/api/admin/providers' && response.status() === 401);
    await page.goto('/#/providers'); await unauthorized; await visible(page.getByRole('heading', { name: 'AI Relay Gateway' }));
    await shows(page, 'Your session expired. Sign in again to continue.'); await fill(page, 'Admin password', PW);
    await click(page, 'Sign in to console'); await visible(page.getByRole('heading', { name: 'Providers', exact: true }));
  });
  test('server rejects an invalid provider URL and preserves the form', async ({ page }) => {
    await signIn(page, 'providers'); await click(page, 'Add Provider');
    const dialog = getDialog(page, 'Add Provider'); await fill(dialog, 'Provider name', 'e2e-server-invalid-url');
    const url = dialog.getByLabel('Base URL'); await url.fill('ftp://invalid.example/v1');
    const rejected = page.waitForResponse((response) =>
      new URL(response.url()).pathname === '/api/admin/providers' && response.request().method() === 'POST');
    await click(dialog, 'Create Provider'); expect((await rejected).status()).toBe(400);
    await visible(dialog.getByRole('alert').filter({ hasText: 'URL scheme must be http or https' }));
    await expect(url).toHaveValue('ftp://invalid.example/v1');
  });
  test('a failed providers read announces the error and retries', async ({ page }) => {
    await signIn(page); const fixture = 'e2e-provider-retry';
    await seed(page, fixture); await failRequest(page, '/providers', 'controlled list failure', false);
    await page.goto('/#/providers'); const alert = page.getByRole('alert').filter({ hasText: 'controlled list failure' });
    await visible(alert); await page.unroute('**/api/admin/providers');
    await click(alert, 'Retry'); await expect(alert).toBeHidden(); await visible(rowWith(page, fixture));
  });
  test('settings persist across reload', async ({ page }) => {
    await signIn(page, 'settings'); const field = page.getByLabel('Maximum failover attempts');
    const toggle = page.getByRole('checkbox', { name: 'Keep retrying pending requests' }); const original = Number(await field.inputValue());
    const next = original >= 40 ? 39 : original + 1; const initial = await adminRead<SettingsDTO>(page, '/settings');
    const initialToggle = initial.keep_retrying_pending_requests; await expect(toggle).toBeChecked({ checked: initialToggle });
    await field.fill('41'); await click(page, 'Save settings'); await expect(field).toHaveAttribute('aria-invalid', 'true');
    await field.fill(String(next));
    await page.getByText('Keep retrying pending requests', { exact: true }).click(); await failRequest(page, '/settings', 'controlled save rejection');
    await click(page, 'Save settings'); await visible(page.getByRole('alert').filter({ hasText: "Couldn't save settings." }));
    await expect(field).toHaveValue(String(next)); await expect(toggle).toBeChecked({ checked: !initialToggle });
    await click(page, 'Save settings'); await visible(page.getByRole('main').getByRole('status').filter({ hasText: 'Settings saved' }));
    await page.reload(); await expect(page.getByLabel('Maximum failover attempts')).toHaveValue(String(next));
    await expect(toggle).toBeChecked({ checked: !initialToggle });
    const saved = await adminRead<SettingsDTO>(page, '/settings'); expect(saved.keep_retrying_pending_requests).toBe(!initial.keep_retrying_pending_requests);
    expect(saved.config_version).toBeGreaterThan(initial.config_version); await visible(page.getByText('settings.update', { exact: true }).first());
  });
  test('maintenance reports success and retains the report after a failed rerun', async ({ page }) => {
    await signIn(page, 'backup'); const run = button(page, 'Run maintenance');
    await run.click(); await showsExactly(page, 'Maintenance completed');
    const report = page.getByRole('region', { name: 'Maintenance report' }).locator('pre'); await expect(report).not.toBeEmpty();
    const previous = await report.textContent();
    await failRequest(page, '/maintenance/run', 'controlled maintenance failure', false); await run.click();
    await visible(page.getByRole('alert').filter({ hasText: "Couldn't run maintenance." })); expect(await report.textContent()).toBe(previous);
  });
  test('real relay traffic appears once across live and durable logs', async ({ page }) => {
    const upstream = await mockUpstream();
    try {
      await signIn(page); const token = await csrf(page);
      const provider = await page.request.post('/api/admin/providers', {
        headers: { 'x-csrf-token': token },
        data: { name: 'e2e-live-upstream', base_url: upstream.url + '/v1', formats: ['openai-chat'], keys: 'safe-upstream-fixture', add_to_default: true },
      });
      expect(provider.status()).toBeLessThan(300);
      const gatewayKey = await page.request.post('/api/admin/gateway-keys', {
        headers: { 'x-csrf-token': token }, data: { name: 'e2e-live-gateway-key' },
      });
      expect(gatewayKey.status()).toBe(201);
      const secret = (await gatewayKey.json()).key as string; await page.goto('/#/logs');
      await visible(page.getByRole('main').getByRole('status').filter({ hasText: /^Live$/ })); await shows(page, 'No request logs recorded');
      const relay = await relayChat(page, secret, 'e2e-model', 'hello'); expect(relay.status()).toBe(200);
      expect(upstream.calls()).toBe(1);
      const requestId = relay.headers()['x-request-id']; expect(requestId).toBeTruthy();
      const details = button(page, `Show details for ${requestId}`); await visible(details);
      await expect.poll(async () => {
        const response = await page.request.get('/api/admin/logs?model=e2e-model'); const { logs } = await response.json();
        return logs.some((log: { request_id: string }) => log.request_id === requestId);
      }).toBe(true);
      const history = page.waitForResponse((response) => new URL(response.url()).pathname === '/api/admin/logs' && response.ok());
      await click(page, 'Refresh logs');
      await (await history).finished(); await expect(button(page, 'Refresh logs')).toBeEnabled(); await expect(details).toHaveCount(1);
    } finally { await upstream.close(); }
  });
});

test.describe.serial('completion', () => {
  test.setTimeout(180_000);
  test.use({ actionTimeout: 10_000 });
  const providerName = 'qa-provider', secondName = 'qa-secondary', model = 'gpt-4o-mini';
  const longModel = 'qa-' + 'long-model-segment-'.repeat(12); let upstream: Awaited<ReturnType<typeof mockUpstream>>;
  let original: object; let providerId: number, secondId: number, routeId: number, secret: string;
  test.beforeAll(async ({ browser, baseURL }) => {
    upstream = await mockUpstream(model);
    await withAdmin(browser, baseURL, async (page) => {
      original = await adminRead(page, '/backup/config');
      const provider = await adminWrite(page, '/providers', {
        name: providerName, base_url: upstream.url + '/v1', formats: ['openai-chat'], keys: randomBytes(24).toString('hex'), alias_prefix: 'qa-key',
        balance_mode: 'custom', balance_path: '/balance', balance_field: 'credit', test_model: model, cb_failure_threshold: 1, cb_cooldown_s: 3600,
        model_map: { [longModel]: model }, drop_codes: '418', drop_message: 'qa-drop',
      });
      providerId = provider.id; secondId = await seed(page, secondName, upstream.url + '/v1');
      const route = await adminWrite(page, '/routes', { name: 'qa-route', model_patterns: [model, longModel], position: 0, provider_ids: [providerId] });
      routeId = route.id;
      const gateway = await adminWrite(page, '/gateway-keys', { name: 'qa-client', route_id: routeId }); secret = gateway.key;
      await adminWrite(page, '/prices/import', { prices: [{
        model, base: { input: 150000, output: 600000 },
        tier: { state: 'supported', threshold_tokens: 128000, rates: { input: 300000, output: 1200000 } },
      }] });
    });
  });
  test.afterAll(async ({ browser, baseURL }) => {
    try {
      if (original) await withAdmin(browser, baseURL, async (page) => { await adminWrite(page, '/restore/config', original); });
    } finally { await upstream?.close(); }
  });
  test('provider creation, diagnostics, edits, activation, and health circuit recovery', async ({ page }) => {
    await signIn(page, 'providers'); await clickExact(page, 'Add Provider');
    const create = getDialog(page, 'Add Provider');
    await fill(create, 'Provider name', 'qa-provider-ui'); await fill(create, 'Base URL', upstream.url + '/v1');
    await clickExact(create, 'Create Provider'); await visible(rowWith(page, 'qa-provider-ui'));
    const row = page.getByRole('row').filter({ has: page.getByText(providerName, { exact: true }) }); await action(page, providerName, 'Edit');
    const dialog = getDialog(page, 'Edit provider'); await clickExact(dialog, 'Test');
    await shows(dialog, /Connected. Found 1 models/); await fill(dialog, 'Base URL', upstream.url + '/diagnostics/v1');
    await submit(dialog, 'Save Changes'); await clickExact(row, 'Models'); await shows(row, 'Fetched 1 models.');
    await action(page, providerName, 'Check Balances'); await shows(row, /12.5/);
    await action(page, providerName, 'Disable'); await showsExactly(row, 'Disabled');
    await action(page, providerName, 'Enable'); await showsExactly(row, 'Enabled');
    const configured = (await providers(page)).find((p) => p.id === providerId); expect(configured?.enabled).toBe(true);
    expect(configured?.base_url).toBe(upstream.url + '/diagnostics/v1'); await page.goto('/#/health');
    await clickExact(page, 'Probe provider ' + providerName); await showsExactly(page, 'Probe healthy');
    upstream.setStatus(503); expect((await relayChat(page, secret, model)).status()).toBe(502);
    upstream.setStatus(200);
    await click(page, 'Refresh health'); await click(page, 'Reset circuit for ' + providerName); await showsExactly(page, 'Circuit reset');
    expect((await providers(page)).find((p) => p.id === providerId)?.circuit?.state).toBe('closed');
    await failRequest(page, '/health', 'controlled health failure'); await click(page, 'Refresh health');
    await shows(page, /Showing the last successful read/); await visible(page.getByRole('heading', { name: providerName, exact: true }));
    await clickExact(page, 'Retry health'); await expect(page.getByText(/Showing the last successful read/)).toBeHidden();
  });
  test('upstream key bulk duplicates, edit, diagnostics, status, and deletion', async ({ page }) => {
    await signIn(page, 'keys'); await clickExact(page, 'Add Keys');
    let dialog = getDialog(page, 'Add API keys'); const fixture = randomBytes(24).toString('hex');
    await choose(page, 'Provider', providerName, dialog);
    await fillExact(dialog, 'API keys', fixture + '\n' + fixture); await fill(dialog, 'Alias prefix (optional)', 'qa-bulk');
    await submit(dialog, 'Encrypt & Add Keys'); await visible(page.getByRole('status').filter({ hasText: /duplicate/i }));
    const added = (await keys(page)).find((key) => key.alias.startsWith('qa-bulk'))!; expect(Boolean(added)).toBe(true);
    await action(page, added.alias, 'Edit'); dialog = getDialog(page, 'Edit API key');
    for (const [label, value] of [['Alias', 'qa-key-edited'], ['Priority', '2'], ['Weight', '3'], ['Max concurrency', '0']]) {
      await fillExact(dialog, label, value);
    }
    await submit(dialog, 'Save changes', true);
    await clickExact(page, 'Test qa-key-edited'); await expect(rowWith(page, 'qa-key-edited')).toContainText(/test|passed|ok/i);
    for (const [command, result] of [['Check balance', '12.5'], ['Disable', 'Disabled'], ['Enable', 'Active']]) {
      await action(page, 'qa-key-edited', command); await expect(rowWith(page, 'qa-key-edited')).toContainText(result);
    }
    upstream.setStatus(402);
    try { await clickExact(page, 'Test qa-key-edited'); await expect(rowWith(page, 'qa-key-edited')).toContainText('Exhausted'); } finally {
      upstream.setStatus(200);
    }
    await action(page, 'qa-key-edited', 'Recheck exhausted');
    await expect.poll(async () => (await keys(page)).find((key) => key.id === added.id)?.status).toBe('active');
    await action(page, 'qa-key-edited', 'Delete');
    await clickExact(page, 'Keep key'); expect((await keys(page)).some((key) => key.id === added.id)).toBe(true);
    await action(page, 'qa-key-edited', 'Delete'); await clickExact(page, 'Delete API key');
    await expect(rowWith(page, 'qa-key-edited')).toHaveCount(0); expect((await keys(page)).some((key) => key.id === added.id)).toBe(false);
  });
  test('custom routes preserve keyboard provider ordering and default restrictions', async ({ page }) => {
    await signIn(page, 'routes'); await clickExact(page, 'Add Route');
    let dialog = getDialog(page, 'Create Route');
    await fillExact(dialog, 'Route name', 'qa-route-ui'); await fill(dialog, 'Model glob patterns', 'qa-custom-*');
    await exactButton(dialog, 'Add ' + providerName).press('Space'); await showsExactly(dialog, '1. ' + providerName);
    await exactButton(dialog, 'Add ' + secondName).press('Space'); await showsExactly(dialog, '2. ' + secondName);
    const moveUp = button(dialog, 'Move ' + secondName + ' up'); await expect(moveUp).toBeEnabled();
    await moveUp.press('Space'); await showsExactly(dialog, '1. ' + secondName);
    await submit(dialog, 'Create Route', true); const configured = await routes(page);
    const route = configured.find((entry) => entry.name === 'qa-route-ui')!; expect(route.provider_ids).toEqual([secondId, providerId]);
    const defaultRoute = configured.find((entry) => entry.is_default)!; await expect(exactButton(page, 'Delete ' + defaultRoute.name)).toHaveCount(0);
    await clickExact(page, 'Edit qa-route-ui'); dialog = getDialog(page, 'Edit Route');
    await exactButton(dialog, 'Remove ' + secondName).press('Space'); await expect(exactButton(dialog, 'Remove ' + secondName)).toHaveCount(0);
    await submit(dialog, 'Save Route');
    expect((await routes(page)).find((entry) => entry.id === route.id)?.provider_ids).toEqual([providerId]);
    await clickExact(page, 'Delete qa-route-ui'); await click(page, 'Keep route'); await visible(exactButton(page, 'Edit qa-route-ui'));
    await clickExact(page, 'Delete qa-route-ui');
    await clickExact(page, 'Delete route'); await expect(exactButton(page, 'Edit qa-route-ui')).toHaveCount(0);
  });
  test('a cap-blocked key can stay manually disabled when the cap changes', async ({ page }) => {
    await signIn(page);
    const { id } = await adminWrite(page, '/gateway-keys', { name: 'qa-capped', spend_limit_usd: '0' }); await page.goto('/#/gateway-keys');
    const edit = exactButton(page, 'Edit qa-capped'); const dialog = getDialog(page, 'Edit Gateway Key');
    const cap = dialog.getByLabel('Lifetime Spend Cap (USD)'); const row = rowWith(page, 'qa-capped');
    await expect(row).toContainText('Cap reached'); await edit.click();
    const keepDisabled = dialog.getByRole('checkbox', { name: 'Keep manually disabled' }); await expect(keepDisabled).not.toBeChecked();
    await keepDisabled.press('Space');
    await cap.fill('25'); await submit(dialog, 'Save Gateway Key'); await expect(row).toContainText('Manually disabled');
    await edit.click(); await cap.clear();
    await submit(dialog, 'Save Gateway Key');
    expect((await clients(page)).find((key) => key.id === id)).toMatchObject({ enabled: false, disabled_reason: 'manual', spend_limit_nano_usd: null });
    await adminWrite(page, '/gateway-keys/' + id, {}, 'DELETE');
  });
  test('gateway keys reveal once, copy, persist limits, disable, and revoke', async ({ page, context }) => {
    await context.grantPermissions(['clipboard-read', 'clipboard-write']); await signIn(page, 'gateway-keys');
    await clickExact(page, 'Create Gateway Key'); let dialog = getDialog(page, 'Create Gateway Key');
    for (const [label, value] of [['Key Name', 'qa-key-ui'], ['Lifetime Spend Cap (USD)', '0'], ['Rate Limit (RPM)', '25'], ['Max Concurrency', '2']]) {
      await fill(dialog, label, value);
    }
    await choose(page, 'Route Binding', 'qa-route', dialog);
    await click(dialog, 'Generate Key'); dialog = getDialog(page, 'New Gateway Key Created (shown once)'); await visible(dialog);
    await shows(dialog, /\$0 spend cap and is disabled/); const generated = await dialog.locator('code').first().textContent();
    await clickExact(dialog, 'Copy Key'); expect(await page.evaluate(() => navigator.clipboard.readText()) === generated).toBe(true);
    await submit(dialog, 'Done', true); await page.reload();
    expect(await page.locator('body').evaluate((body, value) => body.textContent?.includes(value ?? ''), generated)).toBe(false);
    const key = (await clients(page)).find((entry) => entry.name === 'qa-key-ui')!; expect(key.route_id).toBe(routeId);
    expect(key.rpm_limit).toBe(25); expect(key.spend_limit_nano_usd).toBe('0'); expect(key.disabled_reason).toBe('spend_limit');
    const row = rowWith(page, 'qa-key-ui'); await expect(row).toContainText('Cap reached');
    await clickExact(page, 'Edit qa-key-ui'); dialog = getDialog(page, 'Edit Gateway Key');
    await fill(dialog, 'Lifetime Spend Cap (USD)', '12.345678901'); await submit(dialog, 'Save Gateway Key');
    await expect(row).toContainText('Enabled'); await expect(row).toContainText('12.345678901 remaining');
    await clickExact(page, 'Edit qa-key-ui');
    dialog = getDialog(page, 'Edit Gateway Key'); await expect(dialog.getByLabel('Lifetime Spend Cap (USD)')).toHaveValue('12.345678901');
    const enabled = dialog.getByRole('checkbox', { name: 'Enabled', exact: true }); await enabled.press('Space');
    await expect(enabled).not.toBeChecked(); await submit(dialog, 'Save Gateway Key');
    expect((await clients(page)).find((entry) => entry.id === key.id)).toMatchObject({
      enabled: false, disabled_reason: 'manual', spend_limit_nano_usd: '12345678901',
    });
    for (const client of ['Claude Code / Anthropic SDK', 'OpenAI Codex CLI (Responses API)', 'OpenAI SDK / OpenCode']) {
      await visible(page.getByRole('heading', { name: client, exact: true }));
    }
    await action(page, 'qa-key-ui', 'Revoke'); await clickExact(page, 'Keep key'); await visible(rowWith(page, 'qa-key-ui'));
    await action(page, 'qa-key-ui', 'Revoke'); await clickExact(page, 'Revoke key'); await expect(rowWith(page, 'qa-key-ui')).toHaveCount(0);
  });
  test('error rules edit, toggle, classify, and confirm deletion', async ({ page }) => {
    await signIn(page, 'rules'); await clickExact(page, 'Add Rule');
    let dialog = getDialog(page, 'Add Error Rule'); await fill(dialog, 'Priority (lower first)', '0');
    await fillExact(dialog, 'HTTP status codes', '499'); await fill(dialog, 'Body regex (case-insensitive)', 'qa-rule');
    await fillExact(dialog, 'Note', 'qa-rule-ui'); await submit(dialog, 'Create Rule', true);
    const result = await adminRead<{ rules: ErrorRuleDTO[] }>(page, '/rules'); const rule = result.rules.find((entry) => entry.note === 'qa-rule-ui')!;
    await clickExact(page, 'Edit rule #' + rule.id); dialog = getDialog(page, 'Edit Error Rule');
    await fillExact(dialog, 'Note', 'qa-rule-ui-edited'); await submit(dialog, 'Save Rule', true);
    await action(page, 'rule #' + rule.id, 'Disable rule'); await expect(rowWith(page, 'qa-rule-ui-edited')).toContainText('Disabled');
    await action(page, 'rule #' + rule.id, 'Enable rule');
    await fillExact(page, 'HTTP status', '499'); await fill(page, 'Sample response body (JSON or SSE)', 'qa-rule');
    const classified = waitForAdmin(page, '/rules/test'); await click(page, 'Classify Sample');
    const classification = await (await classified).json(); expect(classification.rule_id).toBe(rule.id);
    await expect(page.getByRole('status').filter({ hasText: 'Matched rule' })).toContainText('#' + rule.id); await showsExactly(page, 'Managed in Provider');
    await action(page, 'rule #' + rule.id, 'Delete rule'); await click(page, 'Keep rule'); await visible(rowWith(page, 'qa-rule-ui-edited'));
    await action(page, 'rule #' + rule.id, 'Delete rule');
    await clickExact(page, 'Delete rule'); await expect(rowWith(page, 'qa-rule-ui-edited')).toHaveCount(0);
  });
  test('pricing saves precise overrides and synchronizes both catalog sources', async ({ page }) => {
    await signIn(page, 'models'); await page.getByRole('tab', { name: 'Pricing', exact: true }).click();
    await clickExact(page, 'Edit price for ' + model); const dialog = getDialog(page, 'Edit price override');
    await fillExact(dialog, 'Input (USD per 1M)', '0.1234'); await fillExact(dialog, 'Output (USD per 1M)', '0');
    await submit(dialog, 'Save Price', true); const price = await priceFor(page, model);
    expect(price.override_base.input).toBe(123400); expect(price.override_base.output).toBe(0);
    for (const source of ['LiteLLM', 'OpenRouter']) {
      await choose(page, 'Catalog source', source);
      const synced = waitForAdmin(page, '/prices/sync'); await click(page, 'Sync Prices Now');
      const response = await synced; expect(response.status()).toBe(200);
      expect((await response.json()).source).toBe(source.toLowerCase()); await expect(page.getByText(/Syncing…/, { exact: true })).toBeHidden();
    }
    const readback = await priceFor(page, model); expect(readback.override_base.input).toBe(123400);
    expect(readback.effective_base.input).toBe(123400);
  });
  test('monitoring ranges, logs controls and details use real relay records', async ({ page }) => {
    await signIn(page);
    const first = await relayChat(page, secret, model); expect(first.status()).toBe(200);
    const firstId = first.headers()['x-request-id'];
    // A full history page is required for the gateway to return a cursor.
    for (let index = 0; index < 51; index++) { expect((await relayChat(page, secret, model)).status()).toBe(200); }
    await expect.poll(async () => (await adminRead<{ logs: LogRowDTO[] }>(page, '/logs?limit=100&model=' + model)).logs.length)
      .toBeGreaterThanOrEqual(52);
    for (const view of ['overview', 'analytics']) {
      await page.goto('/#/' + view); const refreshed = waitForAdmin(page, '/stats');
      await clickExact(page, 'Refresh ' + view); expect((await (await refreshed).json()).totals.requests).toBeGreaterThan(0);
      const range = page.waitForResponse((response) => {
        const url = new URL(response.url()); return url.pathname === '/api/admin/stats' && url.searchParams.get('range') === '1h';
      });
      await choose(page, 'Time range', 'Last 1 hour'); expect((await (await range).json()).totals.requests).toBeGreaterThanOrEqual(52);
      const chart = page.getByRole('region', { name: 'Estimated spend and cache read savings', exact: true });
      await button(chart, 'View chart data').press('Space'); await visible(chart.getByRole('table'));
    }
    // Start a fresh browser document so history is tested independently of the live buffer.
    await page.goto('/#/logs');
    await page.reload(); await click(page, 'Pause live logs'); await visible(button(page, 'Resume live logs'));
    await click(page, 'Resume live logs');
    await choose(page, 'Status', '2xx success'); await choose(page, 'Provider', providerName); await fillExact(page, 'Model', model);
    const filtered = page.waitForResponse((response) => {
      const url = new URL(response.url());
      return url.pathname === '/api/admin/logs' && url.searchParams.get('model') === model
        && url.searchParams.get('provider_id') === String(providerId) && url.searchParams.get('status') === 'ok';
    });
    await click(page, 'Apply filters'); const { logs, next_before } = await (await filtered).json();
    expect(next_before).toBeTruthy(); expect(logs.some((row: LogRowDTO) => row.request_id === firstId)).toBe(false);
    const firstRow = exactButton(page, 'Show details for ' + firstId); await expect(firstRow).toHaveCount(0);
    await click(page, 'Load older logs'); await firstRow.click();
    await visible(page.getByRole('heading', { name: 'Attempts', exact: true }).first()); await visible(page.getByText('Request ID', { exact: true }).first());
    for (const name of ['Timing', 'Usage', 'Pricing']) { await visible(page.getByRole('region', { name, exact: true })); }
    await click(page, 'Clear filters');
  });
  test('all data surfaces retain populated and long-value layouts at both widths', async ({ page }) => {
    await signIn(page); const normal = await relayChat(page, secret, model);
    expect(normal.status()).toBe(200); await expect.poll(() => logCount(page, model)).toBeGreaterThan(0);
    const capture = async (fixture: string, expected: Record<string, string>) => {
      for (const width of [320, 1440]) {
        await page.setViewportSize({ width, height: 900 });
        for (const view of VIEWS) {
          await test.step(`${view} ${fixture} ${width}`, async () => {
            await page.goto('/#/' + view);
            if (view === 'backup') { await click(page, 'Run maintenance'); }
            await visible(page.getByRole('main').getByText(expected[view], { exact: true }).filter({ visible: true }).first());
            await visible(exactButton(page, PRIMARY_ACTIONS[view]));
            await checkLayout(page, view); await screenshot(page, `complete-${view}-${fixture}-${width}`);
          });
        }
      }
    };
    const normalValues = {
      overview: model, analytics: model, logs: model, health: providerName, providers: providerName,
      keys: providerName, routes: 'qa-route', 'gateway-keys': 'qa-client', models: model, rules: 'Managed in Provider',
      settings: 'settings.update', backup: 'Maintenance completed',
    };
    await adminWrite(page, '/settings', { max_attempts: 4 }, 'PUT'); await capture('populated', normalValues);
    const longProvider = 'qa-' + 'very-long-provider-name-'.repeat(3); const longRoute = 'qa-' + 'long-route-name-'.repeat(3);
    const longClient = 'qa-' + 'long-client-name-'.repeat(3); const longNote = 'qa-' + 'long-note-'.repeat(15);
    await adminWrite(page, '/providers/' + providerId, {
      name: longProvider, base_url: upstream.url + '/' + 'long/path/'.repeat(12) + 'v1', model_map: { [longModel]: model },
    }, 'PUT');
    const current = (await providers(page)).find((entry) => entry.id === providerId)!;
    await adminWrite(page, '/keys/' + current.keys[0].id, { alias: 'qa-' + 'long-key-alias-'.repeat(5) }, 'PUT');
    await adminWrite(page, '/routes/' + routeId, {
      name: longRoute, model_patterns: [model, longModel], provider_ids: [providerId], position: 0,
    }, 'PUT');
    await adminWrite(page, '/rules', {
      provider_id: providerId, priority: 2, status_codes: '499', action: 'CLIENT_ERROR',
      body_regex: 'qa-' + 'long-error-value-'.repeat(10), note: longNote, enabled: true,
    });
    await adminWrite(page, '/prices/override', { model: longModel, base: { input: 250000, output: 1000000 } }, 'PUT');
    await adminWrite(page, '/gateway-keys', { name: longClient, route_id: routeId }); expect((await relayChat(page, secret, longModel)).status()).toBe(200);
    await expect.poll(() => logCount(page, longModel)).toBeGreaterThan(0);
    await capture('long', {
      ...normalValues, overview: longModel, analytics: longModel, logs: longModel,
      health: longProvider, providers: longProvider, keys: longProvider, routes: longRoute,
      'gateway-keys': longClient, models: longModel, rules: longNote,
    });
  });
});
