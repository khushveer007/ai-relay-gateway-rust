import { readFileSync } from 'node:fs';
import { randomBytes } from 'node:crypto';
import { createServer } from 'node:http';
import { test, expect, type Locator, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import type { GatewayKeyDTO, LogRowDTO, PriceDTO, ProviderDTO, ProviderKeyDTO, RouteDTO, SettingsDTO } from '../src/lib/api';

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

async function setTheme(page: Page, theme: string) {
  await page.addInitScript((t) => localStorage.setItem('gw_theme', t), theme);
}
async function signIn(page: Page) {
  await page.goto('/');
  await page.locator('input[type="password"]').fill(PW);
  await page.getByRole('button', { name: 'Sign in to console' }).click();
  await expect(page.locator('aside[aria-label="Primary navigation"], [aria-label="Primary navigation"]').first()).toBeAttached();
}
async function csrf(page: Page) {
  const r = await page.request.get('/api/admin/session');
  return (await r.json()).csrf_token as string;
}
async function seed(page: Page, name: string, url = 'http://127.0.0.1:9/v1') {
  const token = await csrf(page);
  const r = await page.request.post('/api/admin/providers', { headers: { 'x-csrf-token': token }, data: { name, base_url: url } });
  expect(r.status(), 'seed provider').toBeLessThan(300);
  return (await r.json()).id as number;
}

async function adminRead<T>(page: Page, path: string): Promise<T> {
  const response = await page.request.get('/api/admin' + path);
  expect(response.ok(), path).toBe(true);
  return response.json();
}

async function adminWrite(page: Page, path: string, data: object, method = 'POST') {
  const token = await csrf(page);
  const response = await page.request.fetch('/api/admin' + path, { method, headers: { 'x-csrf-token': token }, data });
  expect(response.ok(), `${method} ${path}`).toBe(true);
  return response.json();
}

async function mockUpstream(model: string) {
  let status = 200;
  const server = createServer((request, response) => {
    response.setHeader('content-type', 'application/json');
    request.resume();
    const path = request.url?.split('?')[0];
    if (path?.endsWith('/v1/models')) {
      response.end(JSON.stringify({ data: [{ id: model }] }));
    } else if (path?.endsWith('/balance')) {
      response.end('{"credit":12.5}');
    } else if (path?.endsWith('/v1/chat/completions')) {
      response.statusCode = status;
      response.end(JSON.stringify(status === 200 ? {
        id: 'chatcmpl-fixture', object: 'chat.completion', model,
        choices: [{ index: 0, message: { role: 'assistant', content: 'ok' }, finish_reason: 'stop' }],
        usage: { prompt_tokens: 2, completion_tokens: 1, total_tokens: 3 },
      } : { error: { message: 'Controlled upstream failure' } }));
    } else {
      response.writeHead(404).end();
    }
  });
  await new Promise<void>((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', resolve);
  });
  const address = server.address();
  if (!address || typeof address === 'string') throw new Error('mock upstream did not bind');
  return {
    url: `http://127.0.0.1:${address.port}`,
    setStatus: (value: number) => { status = value; },
    close: () => new Promise<void>((resolve, reject) => server.close((error) => error ? reject(error) : resolve())),
  };
}

async function relayChat(page: Page, secret: string, model: string) {
  return page.request.post('/v1/chat/completions', {
    headers: { authorization: `Bearer ${secret}` },
    data: { model, messages: [{ role: 'user', content: 'Verification fixture' }] },
  });
}

async function choose(page: Page, label: string, option: string, within: Page | Locator = page) {
  await within.getByRole('button', { name: new RegExp(label + '$', 'i') }).click();
  await page.getByRole('option', { name: option, exact: true }).click();
}

async function action(page: Page, name: string, item: string) {
  await page.getByRole('button', { name: `More actions for ${name}`, exact: true }).click();
  await page.getByRole('menuitem', { name: item, exact: true }).click();
}
async function checkLayout(page: Page, view: string | null) {
  if (view) await expect(page.getByRole('heading', { name: TITLES[view] }).first()).toBeVisible();
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(overflow, 'horizontal overflow').toBeLessThanOrEqual(0);
}
async function axe(page: Page) {
  // React Aria's empty live announcer (role=log > role=img) has a dangling aria-labelledby; library internals, not console UI.
  const r = await new AxeBuilder({ page }).withTags(AXE_TAGS).exclude('[role="log"][aria-live] > [role="img"]').analyze();
  expect(r.violations.map((v) => `${v.id}: ${v.nodes.length}`)).toEqual([]);
}
const mask = (page: Page) => [page.locator('code, pre, [data-secret], input[type="password"]')];

// QA-01/02 matrix: 13 surfaces x 2 themes x 3 widths = 78 screenshots.
for (const theme of THEMES) for (const width of WIDTHS) {
  test.describe(`${theme} ${width}`, () => {
    test.use({ viewport: { width, height: 900 } });
    test('sign-in', async ({ page }) => {
      await setTheme(page, theme);
      await page.goto('/');
      await expect(page.getByRole('heading', { name: 'AI Relay Gateway' })).toBeVisible();
      await expect(page.getByRole('button', { name: 'Sign in to console' })).toBeVisible();
      await checkLayout(page, null);
      await page.screenshot({ path: `${OUT}/signin-${theme}-${width}.png`, fullPage: true, mask: mask(page) });
      await axe(page);
    });
    for (const view of VIEWS) test(view, async ({ page }) => {
      await setTheme(page, theme);
      await signIn(page);
      await page.goto(`/#/${view}`);
      await page.waitForLoadState('networkidle').catch(() => {});
      await checkLayout(page, view);
      await expect(page.getByRole('button', { name: PRIMARY_ACTIONS[view], exact: true })).toBeVisible();
      await page.screenshot({ path: `${OUT}/${view}-${theme}-${width}.png`, fullPage: true, mask: mask(page) });
      await axe(page);
    });
  });
}

// QA-01 states at 320 and 1440.
for (const width of [320, 1440]) test.describe(`states ${width}`, () => {
  test.use({ viewport: { width, height: 900 } });
  for (const [view, { path, initial, loading }] of Object.entries(LISTS)) {
    const matchesList = (url: URL) => url.pathname === '/api/admin' + path;
    test(`${view} initial data`, async ({ page }) => {
      await signIn(page); await page.goto(`/#/${view}`);
      await expect(page.getByText(initial).first()).toBeVisible();
      await checkLayout(page, view);
      await page.screenshot({ path: `${OUT}/state-${view}-initial-${width}.png`, fullPage: true, mask: mask(page) });
    });
    test(`${view} loading`, async ({ page }) => {
      await signIn(page);
      const pending = Promise.withResolvers<void>();
      await page.route(matchesList, async (route) => {
        await pending.promise;
        await route.continue();
      });
      try {
        await page.goto(`/#/${view}`);
        await expect(page.getByRole('status').filter({ hasText: loading }).first()).toBeAttached();
        await checkLayout(page, view);
        await page.screenshot({ path: `${OUT}/state-${view}-loading-${width}.png`, fullPage: true, mask: mask(page) });
      } finally {
        pending.resolve();
      }
      await expect(page.getByText(initial).first()).toBeVisible();
    });
    test(`${view} error`, async ({ page }) => {
      await signIn(page);
      await page.route(matchesList, (route) => route.fulfill({
        status: 500, contentType: 'application/json', body: '{"error":"controlled failure"}',
      }));
      await page.goto(`/#/${view}`);
      await expect(page.getByRole('alert').first()).toBeVisible();
      await checkLayout(page, view);
      await page.screenshot({ path: `${OUT}/state-${view}-error-${width}.png`, fullPage: true, mask: mask(page) });
    });
  }
});

// QA-02 overlays.
test.describe('overlays', () => {
  test('mobile drawer axe', async ({ page }) => {
    await page.setViewportSize({ width: 320, height: 800 });
    await signIn(page);
    await page.getByRole('button', { name: /menu|more/i }).first().click();
    await expect(page.locator('[role="dialog"]').first()).toBeVisible();
    await page.waitForFunction(() => document.getAnimations().every((a) => a.playState !== 'running')); // axe mid slide-in reads partial opacity as low contrast
    await axe(page);
  });
  test('provider dialog axe', async ({ page }) => {
    await signIn(page); await page.goto('/#/providers');
    await page.getByRole('button', { name: 'Add Provider' }).click();
    await expect(page.locator('[role="dialog"]').first()).toBeVisible(); await page.waitForFunction(() => document.getAnimations().every((a) => a.playState !== 'running')); // axe mid fade-in reads partial opacity as low contrast
    await axe(page);
  });
});

// QA-03 automatable workflows.
test.describe('workflows', () => {
  test('sign-in rejected then accepted', async ({ page }) => {
    await page.goto('/');
    await page.locator('input[type="password"]').fill('definitely-wrong');
    await page.getByRole('button', { name: 'Sign in to console' }).click();
    await expect(page.locator('[data-slot="field-error"]').first()).toBeVisible();
    await signIn(page);
  });
  test('sign-in recovers from a failed session check and preserves the deep link', async ({ page }) => {
    await page.route('**/api/admin/session', (route) => route.fulfill({
      status: 500, contentType: 'application/json', body: '{"error":"controlled session check failure"}',
    }), { times: 1 });
    await page.goto('/#/routes');
    await page.getByRole('button', { name: 'Retry session check' }).click();
    const form = page.getByRole('button', { name: 'Sign in to console' });
    await form.click();
    await expect(page.getByText('Enter your admin password.', { exact: true })).toBeVisible();
    const login = Promise.withResolvers<void>();
    await page.route('**/api/admin/login', async (route) => {
      await login.promise;
      await route.continue();
    }, { times: 1 });
    try {
      await page.getByLabel('Admin password').fill(PW);
      await page.getByLabel('Admin password').press('Enter');
      await expect(page.getByRole('button', { name: 'Signing in...' })).toBeVisible();
    } finally {
      login.resolve();
    }
    await expect(page.getByRole('heading', { name: TITLES.routes })).toBeVisible();
    await page.reload();
    await expect(page.getByRole('heading', { name: TITLES.routes })).toBeVisible();
    await page.getByRole('button', { name: 'Sign out', exact: true }).filter({ visible: true }).click();
    await expect(page.getByText('Signed out.', { exact: true })).toBeVisible();
  });
  test('native URL validation keeps input', async ({ page }) => {
    await signIn(page); await page.goto('/#/providers');
    await page.getByRole('button', { name: 'Add Provider' }).click();
    const dialog = page.locator('[role="dialog"]').first();
    await dialog.getByLabel(/provider name/i).first().fill('e2e-bad-url');
    await dialog.getByLabel(/base url/i).first().fill('not a url');
    await dialog.getByRole('button', { name: /save|create|add/i }).last().click();
    await expect.poll(() => dialog.getByLabel(/base url/i).first().evaluate((e: HTMLInputElement) => e.validity.valid)).toBe(false); // native type=url validation: browser bubble, no DOM error, no POST
    await expect(dialog.getByLabel(/base url/i).first()).toHaveValue('not a url');
  });
  test('destructive cancel sends zero writes, confirm deletes', async ({ page }) => {
    await signIn(page);
    const name = `e2e-del-${Date.now()}`;
    await seed(page, name);
    await page.goto('/#/providers');
    const writes: string[] = [];
    page.on('request', (r) => { if (r.method() === 'DELETE') writes.push(r.url()); });
    const row = page.getByRole('row').filter({ hasText: name });
    await expect(row).toBeVisible();
    const openDelete = async () => { await page.getByRole('button', { name: `More actions for ${name}` }).click(); await page.getByRole('menuitem', { name: 'Delete' }).click(); };
    await openDelete();
    await page.getByRole('button', { name: 'Keep provider' }).click();
    expect(writes).toHaveLength(0);
    await expect(row).toBeVisible();
    await openDelete();
    await page.getByRole('button', { name: 'Delete provider', exact: true }).click();
    await expect.poll(() => writes.length).toBe(1);
    await expect(row).toHaveCount(0);
  });
  test('backup downloads and same-gateway restore preserve configuration on cancel', async ({ page }) => {
    await signIn(page);
    await page.goto('/#/backup');
    const [sqlite] = await Promise.all([
      page.waitForEvent('download'),
      page.getByRole('button', { name: 'Download SQLite backup' }).click(),
    ]);
    expect(sqlite.suggestedFilename()).toMatch(/\.sqlite$/);
    expect(readFileSync(await sqlite.path()).subarray(0, 16).toString()).toBe('SQLite format 3\0');

    const [json] = await Promise.all([
      page.waitForEvent('download'),
      page.getByRole('button', { name: 'Export encrypted JSON' }).click(),
    ]);
    expect(json.suggestedFilename()).toMatch(/\.json$/);
    const bundle = readFileSync(await json.path());
    expect(Number.isInteger(JSON.parse(bundle.toString()).version)).toBe(true);

    const fixture = 'e2e-after-export';
    await seed(page, fixture);
    const fixtureExists = async () => {
      const response = await page.request.get('/api/admin/providers');
      const { providers } = await response.json();
      return providers.some((provider: { name: string }) => provider.name === fixture);
    };
    const picker = page.getByLabel('Choose JSON bundle');
    const dialog = page.getByRole('alertdialog', { name: 'Restore configuration?' });
    let writes = 0;
    page.on('request', (request) => {
      if (new URL(request.url()).pathname === '/api/admin/restore/config' && request.method() === 'POST') writes += 1;
    });
    await picker.setInputFiles({ name: 'invalid.json', mimeType: 'application/json', buffer: Buffer.from('{') });
    await expect(page.getByText(/Couldn't read this configuration JSON/)).toBeVisible();
    await picker.setInputFiles({ name: 'incomplete.json', mimeType: 'application/json', buffer: Buffer.from('{}') });
    await dialog.getByRole('button', { name: 'Restore configuration' }).click();
    await expect(page.getByText(/gateway couldn't restore this bundle/)).toBeVisible();
    expect(await fixtureExists()).toBe(true);

    const file = { name: json.suggestedFilename(), mimeType: 'application/json', buffer: bundle };
    await picker.setInputFiles(file);
    await dialog.getByRole('button', { name: 'Keep current configuration' }).click();
    await expect(dialog).toBeHidden();
    expect(writes).toBe(1);
    expect(await fixtureExists()).toBe(true);

    await picker.setInputFiles(file);
    await dialog.getByRole('button', { name: 'Restore configuration' }).click();
    await expect(page.getByText(/Restored \d+ providers and \d+ routes/)).toBeVisible();
    expect(writes).toBe(2);
    expect(await fixtureExists()).toBe(false);
  });
  test('live events connect and reconnect', async ({ page }) => {
    // A finite SSE response closes the browser's first connection. Its retry reaches the gateway.
    await page.route('**/api/admin/events', (route) => route.fulfill({
      contentType: 'text/event-stream',
      body: 'retry: 1000\n\n',
    }), { times: 1 });
    await signIn(page);
    await page.goto('/#/logs');
    const status = page.getByRole('main').getByRole('status').filter({ hasText: /Reconnecting|^Live$/ });
    await expect(status).toHaveText('Reconnecting to live updates…');
    await expect(status).toHaveText('Live', { timeout: 10_000 });
  });

  test('session expiry returns the operator to sign-in', async ({ page }) => {
    await signIn(page);
    await page.context().clearCookies({ name: 'gw_session' });
    const unauthorized = page.waitForResponse((response) =>
      new URL(response.url()).pathname === '/api/admin/providers' && response.status() === 401);
    await page.goto('/#/providers');
    await unauthorized;
    await expect(page.getByRole('heading', { name: 'AI Relay Gateway' })).toBeVisible();
    await expect(page.getByText('Your session expired. Sign in again to continue.')).toBeVisible();
    await page.getByLabel('Admin password').fill(PW);
    await page.getByRole('button', { name: 'Sign in to console' }).click();
    await expect(page.getByRole('heading', { name: 'Providers', exact: true })).toBeVisible();
  });

  test('server rejects an invalid provider URL and preserves the form', async ({ page }) => {
    await signIn(page);
    await page.goto('/#/providers');
    await page.getByRole('button', { name: 'Add Provider' }).click();
    const dialog = page.getByRole('dialog', { name: 'Add Provider' });
    await dialog.getByLabel('Provider name').fill('e2e-server-invalid-url');
    const url = dialog.getByLabel('Base URL');
    await url.fill('ftp://invalid.example/v1');
    const rejected = page.waitForResponse((response) =>
      new URL(response.url()).pathname === '/api/admin/providers' && response.request().method() === 'POST');
    await dialog.getByRole('button', { name: 'Create Provider' }).click();
    expect((await rejected).status()).toBe(400);
    await expect(dialog.getByRole('alert').filter({ hasText: 'URL scheme must be http or https' })).toBeVisible();
    await expect(url).toHaveValue('ftp://invalid.example/v1');
  });

  test('a failed providers read announces the error and retries', async ({ page }) => {
    await signIn(page);
    const fixture = 'e2e-provider-retry';
    await seed(page, fixture);
    const headers = { 'content-type': 'application/json' };
    await page.route('**/api/admin/providers', (route) => route.fulfill({
      status: 500, headers, body: '{"error":"controlled list failure"}',
    }));
    await page.goto('/#/providers');
    const alert = page.getByRole('alert').filter({ hasText: 'controlled list failure' });
    await expect(alert).toBeVisible();
    await page.unroute('**/api/admin/providers');
    await alert.getByRole('button', { name: 'Retry' }).click();
    await expect(alert).toBeHidden();
    await expect(page.getByRole('row').filter({ hasText: fixture })).toBeVisible();
  });

  test('settings persist across reload', async ({ page }) => {
    await signIn(page);
    await page.goto('/#/settings');
    const field = page.getByLabel('Maximum failover attempts');
    const toggle = page.getByRole('checkbox', { name: 'Keep retrying pending requests' });
    const original = Number(await field.inputValue());
    const next = original >= 40 ? 39 : original + 1;
    const initial = await adminRead<SettingsDTO>(page, '/settings');
    if (initial.keep_retrying_pending_requests) {
      await expect(toggle).toBeChecked();
    } else {
      await expect(toggle).not.toBeChecked();
    }
    await field.fill('41');
    await page.getByRole('button', { name: 'Save settings' }).click();
    await expect(field).toHaveAttribute('aria-invalid', 'true');
    await field.fill(String(next));
    await page.getByText('Keep retrying pending requests', { exact: true }).click();
    await page.route('**/api/admin/settings', (route) => route.fulfill({
      status: 500, contentType: 'application/json', body: '{"error":"controlled save rejection"}',
    }), { times: 1 });
    await page.getByRole('button', { name: 'Save settings' }).click();
    await expect(page.getByRole('alert').filter({ hasText: "Couldn't save settings." })).toBeVisible();
    await expect(field).toHaveValue(String(next));
    if (initial.keep_retrying_pending_requests) {
      await expect(toggle).not.toBeChecked();
    } else {
      await expect(toggle).toBeChecked();
    }
    await page.getByRole('button', { name: 'Save settings' }).click();
    await expect(page.getByRole('main').getByRole('status').filter({ hasText: 'Settings saved' })).toBeVisible();
    await page.reload();
    await expect(page.getByLabel('Maximum failover attempts')).toHaveValue(String(next));
    const reloadedToggle = page.getByRole('checkbox', { name: 'Keep retrying pending requests' });
    if (initial.keep_retrying_pending_requests) {
      await expect(reloadedToggle).not.toBeChecked();
    } else {
      await expect(reloadedToggle).toBeChecked();
    }
    const saved = await adminRead<SettingsDTO>(page, '/settings');
    expect(saved.keep_retrying_pending_requests).toBe(!initial.keep_retrying_pending_requests);
    expect(saved.config_version).toBeGreaterThan(initial.config_version);
    await expect(page.getByText('settings.update', { exact: true }).first()).toBeVisible();
  });

  test('maintenance reports success and retains the report after a failed rerun', async ({ page }) => {
    await signIn(page);
    await page.goto('/#/backup');
    const run = page.getByRole('button', { name: 'Run maintenance' });
    await run.click();
    await expect(page.getByText('Maintenance completed', { exact: true })).toBeVisible();
    const report = page.getByRole('region', { name: 'Maintenance report' }).locator('pre');
    await expect(report).not.toBeEmpty();
    const previous = await report.textContent();
    await page.route('**/api/admin/maintenance/run', (route) => route.fulfill({
      status: 500, contentType: 'application/json', body: '{"error":"controlled maintenance failure"}',
    }));
    await run.click();
    await expect(page.getByRole('alert').filter({ hasText: "Couldn't run maintenance." })).toBeVisible();
    expect(await report.textContent()).toBe(previous);
  });

  test('real relay traffic appears once across live and durable logs', async ({ page }) => {
    let chatCalls = 0;
    const upstream = createServer((request, response) => {
      response.setHeader('content-type', 'application/json');
      if (request.url === '/v1/models') {
        response.end('{"data":[]}');
        return;
      }
      if (request.method !== 'POST' || request.url !== '/v1/chat/completions') {
        response.writeHead(404).end();
        return;
      }
      request.resume();
      chatCalls += 1;
      response.end(JSON.stringify({
        id: 'chatcmpl-e2e', object: 'chat.completion',
        choices: [{ index: 0, message: { role: 'assistant', content: 'ok' }, finish_reason: 'stop' }],
        usage: { prompt_tokens: 1, completion_tokens: 1, total_tokens: 2 },
      }));
    });
    await new Promise<void>((resolve) => upstream.listen(0, '127.0.0.1', resolve));
    const address = upstream.address();
    if (!address || typeof address === 'string') throw new Error('mock upstream did not bind');
    try {
      await signIn(page);
      const token = await csrf(page);
      const provider = await page.request.post('/api/admin/providers', {
        headers: { 'x-csrf-token': token },
        data: { name: 'e2e-live-upstream', base_url: `http://127.0.0.1:${address.port}/v1`, formats: ['openai-chat'], keys: 'safe-upstream-fixture', add_to_default: true },
      });
      expect(provider.status()).toBeLessThan(300);
      const gatewayKey = await page.request.post('/api/admin/gateway-keys', {
        headers: { 'x-csrf-token': token },
        data: { name: 'e2e-live-gateway-key' },
      });
      expect(gatewayKey.status()).toBe(201);
      const secret = (await gatewayKey.json()).key as string;
      await page.goto('/#/logs');
      await expect(page.getByRole('main').getByRole('status').filter({ hasText: /^Live$/ })).toBeVisible();
      await expect(page.getByText('No request logs recorded')).toBeVisible();
      const relay = await page.request.post('/v1/chat/completions', {
        headers: { authorization: `Bearer ${secret}` },
        data: { model: 'e2e-model', messages: [{ role: 'user', content: 'hello' }] },
      });
      expect(relay.status()).toBe(200);
      expect(chatCalls).toBe(1);
      const requestId = relay.headers()['x-request-id'];
      expect(requestId).toBeTruthy();
      const details = page.getByRole('button', { name: `Show details for ${requestId}` });
      await expect(details).toBeVisible();
      await expect.poll(async () => {
        const response = await page.request.get('/api/admin/logs?model=e2e-model');
        const { logs } = await response.json();
        return logs.some((log: { request_id: string }) => log.request_id === requestId);
      }).toBe(true);
      const history = page.waitForResponse((response) =>
        new URL(response.url()).pathname === '/api/admin/logs' && response.ok());
      await page.getByRole('button', { name: 'Refresh logs' }).click();
      await (await history).finished();
      await expect(page.getByRole('button', { name: 'Refresh logs' })).toBeEnabled();
      await expect(details).toHaveCount(1);
    } finally {
      await new Promise<void>((resolve, reject) => upstream.close((error) => error ? reject(error) : resolve()));
    }
  });
});

test.describe.serial('completion', () => {
  test.setTimeout(180_000);
  test.use({ actionTimeout: 10_000 });
  const providerName = 'qa-provider';
  const secondName = 'qa-secondary';
  const model = 'gpt-4o-mini';
  const longModel = 'qa-' + 'long-model-segment-'.repeat(12);
  let upstream: Awaited<ReturnType<typeof mockUpstream>>;
  let original: object;
  let providerId: number;
  let secondId: number;
  let routeId: number;
  let secret: string;

  test.beforeAll(async ({ browser, baseURL }) => {
    upstream = await mockUpstream(model);
    const context = await browser.newContext({ baseURL });
    const page = await context.newPage();
    try {
      await signIn(page);
      original = await adminRead(page, '/backup/config');
      const provider = await adminWrite(page, '/providers', {
        name: providerName, base_url: upstream.url + '/v1', formats: ['openai-chat'],
        keys: randomBytes(24).toString('hex'), alias_prefix: 'qa-key',
        balance_mode: 'custom', balance_path: '/balance', balance_field: 'credit',
        test_model: model, cb_failure_threshold: 1, cb_cooldown_s: 3600,
        model_map: { [longModel]: model }, drop_codes: '418', drop_message: 'qa-drop',
      });
      providerId = provider.id;
      secondId = await seed(page, secondName, upstream.url + '/v1');
      const route = await adminWrite(page, '/routes', {
        name: 'qa-route', model_patterns: [model, longModel], position: 0, provider_ids: [providerId],
      });
      routeId = route.id;
      const gateway = await adminWrite(page, '/gateway-keys', { name: 'qa-client', route_id: routeId });
      secret = gateway.key;
      await adminWrite(page, '/prices/import', { prices: [{
        model, base: { input: 150000, output: 600000 },
        tier: { state: 'supported', threshold_tokens: 128000, rates: { input: 300000, output: 1200000 } },
      }] });
    } finally {
      await context.close();
    }
  });

  test.afterAll(async ({ browser, baseURL }) => {
    try {
      if (original) {
        const context = await browser.newContext({ baseURL });
        try {
          const page = await context.newPage();
          await signIn(page);
          await adminWrite(page, '/restore/config', original);
        } finally {
          await context.close();
        }
      }
    } finally {
      await upstream?.close();
    }
  });

  test('provider creation, diagnostics, edits, activation, and health circuit recovery', async ({ page }) => {
    await signIn(page);
    await page.goto('/#/providers');
    await page.getByRole('button', { name: 'Add Provider', exact: true }).click();
    const create = page.getByRole('dialog', { name: 'Add Provider' });
    await create.getByLabel('Provider name').fill('qa-provider-ui');
    await create.getByLabel('Base URL').fill(upstream.url + '/v1');
    await create.getByRole('button', { name: 'Create Provider', exact: true }).click();
    await expect(page.getByRole('row').filter({ hasText: 'qa-provider-ui' })).toBeVisible();
    const row = page.getByRole('row').filter({ has: page.getByText(providerName, { exact: true }) });
    await action(page, providerName, 'Edit');
    let dialog = page.getByRole('dialog', { name: 'Edit provider' });
    await dialog.getByRole('button', { name: 'Test', exact: true }).click();
    await expect(dialog.getByText(/Connected. Found 1 models/)).toBeVisible();
    await dialog.getByLabel('Base URL').fill(upstream.url + '/diagnostics/v1');
    await dialog.getByRole('button', { name: 'Save Changes' }).click();
    await expect(dialog).toBeHidden();
    await row.getByRole('button', { name: 'Models', exact: true }).click();
    await expect(row.getByText('Fetched 1 models.')).toBeVisible();
    await action(page, providerName, 'Check Balances');
    await expect(row.getByText(/12.5/)).toBeVisible();
    await action(page, providerName, 'Disable');
    await expect(row.getByText('Disabled', { exact: true })).toBeVisible();
    await action(page, providerName, 'Enable');
    await expect(row.getByText('Enabled', { exact: true })).toBeVisible();
    const { providers } = await adminRead<{ providers: ProviderDTO[] }>(page, '/providers');
    expect(providers.find((p) => p.id === providerId)?.enabled).toBe(true);
    expect(providers.find((p) => p.id === providerId)?.base_url).toBe(upstream.url + '/diagnostics/v1');

    await page.goto('/#/health');
    await page.getByRole('button', { name: 'Probe provider ' + providerName, exact: true }).click();
    await expect(page.getByText('Probe healthy', { exact: true })).toBeVisible();
    upstream.setStatus(503);
    expect((await relayChat(page, secret, model)).status()).toBe(502);
    upstream.setStatus(200);
    await page.getByRole('button', { name: 'Refresh health' }).click();
    await page.getByRole('button', { name: 'Reset circuit for ' + providerName }).click();
    await expect(page.getByText('Circuit reset', { exact: true })).toBeVisible();
    const { providers: after } = await adminRead<{ providers: ProviderDTO[] }>(page, '/providers');
    expect(after.find((p) => p.id === providerId)?.circuit?.state).toBe('closed');
    await page.route('**/api/admin/health', (route) => route.fulfill({
      status: 500, contentType: 'application/json', body: '{"error":"controlled health failure"}',
    }), { times: 1 });
    await page.getByRole('button', { name: 'Refresh health' }).click();
    await expect(page.getByText(/Showing the last successful read/)).toBeVisible();
    await expect(page.getByRole('heading', { name: providerName, exact: true })).toBeVisible();
    await page.getByRole('button', { name: 'Retry health', exact: true }).click();
    await expect(page.getByText(/Showing the last successful read/)).toBeHidden();
  });

  test('upstream key bulk duplicates, edit, diagnostics, status, and deletion', async ({ page }) => {
    await signIn(page);
    await page.goto('/#/keys');
    await page.getByRole('button', { name: 'Add Keys', exact: true }).click();
    let dialog = page.getByRole('dialog', { name: 'Add API keys' });
    const fixture = randomBytes(24).toString('hex');
    await choose(page, 'Provider', providerName, dialog);
    await dialog.getByLabel('API keys', { exact: true }).fill(fixture + '\n' + fixture);
    await dialog.getByLabel('Alias prefix (optional)').fill('qa-bulk');
    await dialog.getByRole('button', { name: 'Encrypt & Add Keys' }).click();
    await expect(dialog).toBeHidden();
    await expect(page.getByRole('status').filter({ hasText: /duplicate/i })).toBeVisible();
    let { keys } = await adminRead<{ keys: ProviderKeyDTO[] }>(page, '/keys');
    const added = keys.find((key) => key.alias.startsWith('qa-bulk'))!;
    expect(Boolean(added)).toBe(true);
    await action(page, added.alias, 'Edit');
    dialog = page.getByRole('dialog', { name: 'Edit API key' });
    await dialog.getByLabel('Alias', { exact: true }).fill('qa-key-edited');
    await dialog.getByLabel('Priority', { exact: true }).fill('2');
    await dialog.getByLabel('Weight', { exact: true }).fill('3');
    await dialog.getByLabel('Max concurrency', { exact: true }).fill('0');
    await dialog.getByRole('button', { name: 'Save changes', exact: true }).click();
    await expect(dialog).toBeHidden();
    await page.getByRole('button', { name: 'Test qa-key-edited', exact: true }).click();
    await expect(page.getByRole('row').filter({ hasText: 'qa-key-edited' })).toContainText(/test|passed|ok/i);
    await action(page, 'qa-key-edited', 'Check balance');
    await expect(page.getByRole('row').filter({ hasText: 'qa-key-edited' })).toContainText('12.5');
    await action(page, 'qa-key-edited', 'Disable');
    await expect(page.getByRole('row').filter({ hasText: 'qa-key-edited' })).toContainText('Disabled');
    await action(page, 'qa-key-edited', 'Enable');
    await expect(page.getByRole('row').filter({ hasText: 'qa-key-edited' })).toContainText('Active');
    upstream.setStatus(402);
    try {
      await page.getByRole('button', { name: 'Test qa-key-edited', exact: true }).click();
      await expect(page.getByRole('row').filter({ hasText: 'qa-key-edited' })).toContainText('Exhausted');
    } finally {
      upstream.setStatus(200);
    }
    await action(page, 'qa-key-edited', 'Recheck exhausted');
    await expect.poll(async () => {
      const result = await adminRead<{ keys: ProviderKeyDTO[] }>(page, '/keys');
      return result.keys.find((key) => key.id === added.id)?.status;
    }).toBe('active');
    await action(page, 'qa-key-edited', 'Delete');
    await page.getByRole('button', { name: 'Keep key', exact: true }).click();
    expect((await adminRead<{ keys: ProviderKeyDTO[] }>(page, '/keys')).keys.some((key) => key.id === added.id)).toBe(true);
    await action(page, 'qa-key-edited', 'Delete');
    await page.getByRole('button', { name: 'Delete API key', exact: true }).click();
    await expect(page.getByRole('row').filter({ hasText: 'qa-key-edited' })).toHaveCount(0);
    keys = (await adminRead<{ keys: ProviderKeyDTO[] }>(page, '/keys')).keys;
    expect(keys.some((key) => key.id === added.id)).toBe(false);
  });

  test('custom routes preserve keyboard provider ordering and default restrictions', async ({ page }) => {
    await signIn(page);
    await page.goto('/#/routes');
    await page.getByRole('button', { name: 'Add Route', exact: true }).click();
    let dialog = page.getByRole('dialog', { name: 'Create Route' });
    await dialog.getByLabel('Route name', { exact: true }).fill('qa-route-ui');
    await dialog.getByLabel('Model glob patterns').fill('qa-custom-*');
    await dialog.getByRole('button', { name: 'Add ' + providerName, exact: true }).press('Space');
    await expect(dialog.getByText('1. ' + providerName, { exact: true })).toBeVisible();
    await dialog.getByRole('button', { name: 'Add ' + secondName, exact: true }).press('Space');
    await expect(dialog.getByText('2. ' + secondName, { exact: true })).toBeVisible();
    const moveUp = dialog.getByRole('button', { name: 'Move ' + secondName + ' up' });
    await expect(moveUp).toBeEnabled();
    await moveUp.press('Space');
    await expect(dialog.getByText('1. ' + secondName, { exact: true })).toBeVisible();
    await dialog.getByRole('button', { name: 'Create Route', exact: true }).click();
    await expect(dialog).toBeHidden();
    let { routes } = await adminRead<{ routes: RouteDTO[] }>(page, '/routes');
    const route = routes.find((entry) => entry.name === 'qa-route-ui')!;
    expect(route.provider_ids).toEqual([secondId, providerId]);
    const defaultRoute = routes.find((entry) => entry.is_default)!;
    await expect(page.getByRole('button', { name: 'Delete ' + defaultRoute.name, exact: true })).toHaveCount(0);
    await page.getByRole('button', { name: 'Edit qa-route-ui', exact: true }).click();
    dialog = page.getByRole('dialog', { name: 'Edit Route' });
    await dialog.getByRole('button', { name: 'Remove ' + secondName, exact: true }).press('Space');
    await expect(dialog.getByRole('button', { name: 'Remove ' + secondName, exact: true })).toHaveCount(0);
    await dialog.getByRole('button', { name: 'Save Route' }).click();
    await expect(dialog).toBeHidden();
    routes = (await adminRead<{ routes: RouteDTO[] }>(page, '/routes')).routes;
    expect(routes.find((entry) => entry.id === route.id)?.provider_ids).toEqual([providerId]);
    await page.getByRole('button', { name: 'Delete qa-route-ui', exact: true }).click();
    await page.getByRole('button', { name: 'Keep route' }).click();
    await expect(page.getByRole('button', { name: 'Edit qa-route-ui', exact: true })).toBeVisible();
    await page.getByRole('button', { name: 'Delete qa-route-ui', exact: true }).click();
    await page.getByRole('button', { name: 'Delete route', exact: true }).click();
    await expect(page.getByRole('button', { name: 'Edit qa-route-ui', exact: true })).toHaveCount(0);
  });

  test('a cap-blocked key can stay manually disabled when the cap changes', async ({ page }) => {
    await signIn(page);
    const { id } = await adminWrite(page, '/gateway-keys', { name: 'qa-capped', spend_limit_usd: '0' });
    await page.goto('/#/gateway-keys');
    const edit = page.getByRole('button', { name: 'Edit qa-capped', exact: true });
    const dialog = page.getByRole('dialog', { name: 'Edit Gateway Key' });
    const cap = dialog.getByLabel('Lifetime Spend Cap (USD)');
    const save = dialog.getByRole('button', { name: 'Save Gateway Key' });
    const row = page.getByRole('row').filter({ hasText: 'qa-capped' });
    await expect(row).toContainText('Cap reached');
    await edit.click();
    const keepDisabled = dialog.getByRole('checkbox', { name: 'Keep manually disabled' });
    await expect(keepDisabled).not.toBeChecked();
    await keepDisabled.press('Space');
    await cap.fill('25');
    await save.click();
    await expect(dialog).toBeHidden();
    await expect(row).toContainText('Manually disabled');
    await edit.click();
    await cap.clear();
    await save.click();
    await expect(dialog).toBeHidden();
    const { keys } = await adminRead<{ keys: GatewayKeyDTO[] }>(page, '/gateway-keys');
    expect(keys.find((key) => key.id === id)).toMatchObject({
      enabled: false, disabled_reason: 'manual', spend_limit_nano_usd: null,
    });
    await adminWrite(page, '/gateway-keys/' + id, {}, 'DELETE');
  });

  test('gateway keys reveal once, copy, persist limits, disable, and revoke', async ({ page, context }) => {
    await context.grantPermissions(['clipboard-read', 'clipboard-write']);
    await signIn(page);
    await page.goto('/#/gateway-keys');
    await page.getByRole('button', { name: 'Create Gateway Key', exact: true }).click();
    let dialog = page.getByRole('dialog', { name: 'Create Gateway Key' });
    await dialog.getByLabel('Key Name').fill('qa-key-ui');
    await dialog.getByLabel('Lifetime Spend Cap (USD)').fill('0');
    await dialog.getByLabel('Rate Limit (RPM)').fill('25');
    await dialog.getByLabel('Max Concurrency').fill('2');
    await choose(page, 'Route Binding', 'qa-route', dialog);
    await dialog.getByRole('button', { name: 'Generate Key' }).click();
    dialog = page.getByRole('dialog', { name: 'New Gateway Key Created (shown once)' });
    await expect(dialog).toBeVisible();
    await expect(dialog.getByText(/\$0 spend cap and is disabled/)).toBeVisible();
    const generated = await dialog.locator('code').first().textContent();
    await dialog.getByRole('button', { name: 'Copy Key', exact: true }).click();
    expect(await page.evaluate(() => navigator.clipboard.readText()) === generated).toBe(true);
    await dialog.getByRole('button', { name: 'Done', exact: true }).click();
    await expect(dialog).toBeHidden();
    await page.reload();
    expect(await page.locator('body').evaluate((body, value) => body.textContent?.includes(value ?? ''), generated)).toBe(false);
    let { keys } = await adminRead<{ keys: GatewayKeyDTO[] }>(page, '/gateway-keys');
    const key = keys.find((entry) => entry.name === 'qa-key-ui')!;
    expect(key.route_id).toBe(routeId);
    expect(key.rpm_limit).toBe(25);
    expect(key.spend_limit_nano_usd).toBe('0');
    expect(key.disabled_reason).toBe('spend_limit');
    const row = page.getByRole('row').filter({ hasText: 'qa-key-ui' });
    await expect(row).toContainText('Cap reached');
    await page.getByRole('button', { name: 'Edit qa-key-ui', exact: true }).click();
    dialog = page.getByRole('dialog', { name: 'Edit Gateway Key' });
    await dialog.getByLabel('Lifetime Spend Cap (USD)').fill('12.345678901');
    await dialog.getByRole('button', { name: 'Save Gateway Key' }).click();
    await expect(dialog).toBeHidden();
    await expect(row).toContainText('Enabled');
    await expect(row).toContainText('12.345678901 remaining');
    await page.getByRole('button', { name: 'Edit qa-key-ui', exact: true }).click();
    dialog = page.getByRole('dialog', { name: 'Edit Gateway Key' });
    await expect(dialog.getByLabel('Lifetime Spend Cap (USD)')).toHaveValue('12.345678901');
    const enabled = dialog.getByRole('checkbox', { name: 'Enabled', exact: true });
    await enabled.press('Space');
    await expect(enabled).not.toBeChecked();
    await dialog.getByRole('button', { name: 'Save Gateway Key' }).click();
    await expect(dialog).toBeHidden();
    keys = (await adminRead<{ keys: GatewayKeyDTO[] }>(page, '/gateway-keys')).keys;
    expect(keys.find((entry) => entry.id === key.id)).toMatchObject({
      enabled: false, disabled_reason: 'manual', spend_limit_nano_usd: '12345678901',
    });
    for (const client of ['Claude Code / Anthropic SDK', 'OpenAI Codex CLI (Responses API)', 'OpenAI SDK / OpenCode']) {
      await expect(page.getByRole('heading', { name: client, exact: true })).toBeVisible();
    }
    await action(page, 'qa-key-ui', 'Revoke');
    await page.getByRole('button', { name: 'Keep key', exact: true }).click();
    await expect(page.getByRole('row').filter({ hasText: 'qa-key-ui' })).toBeVisible();
    await action(page, 'qa-key-ui', 'Revoke');
    await page.getByRole('button', { name: 'Revoke key', exact: true }).click();
    await expect(page.getByRole('row').filter({ hasText: 'qa-key-ui' })).toHaveCount(0);
  });

  test('error rules edit, toggle, classify, and confirm deletion', async ({ page }) => {
    await signIn(page);
    await page.goto('/#/rules');
    await page.getByRole('button', { name: 'Add Rule', exact: true }).click();
    let dialog = page.getByRole('dialog', { name: 'Add Error Rule' });
    await dialog.getByLabel('Priority (lower first)').fill('0');
    await dialog.getByLabel('HTTP status codes', { exact: true }).fill('499');
    await dialog.getByLabel('Body regex (case-insensitive)').fill('qa-rule');
    await dialog.getByLabel('Note', { exact: true }).fill('qa-rule-ui');
    await dialog.getByRole('button', { name: 'Create Rule', exact: true }).click();
    await expect(dialog).toBeHidden();
    const result = await adminRead<{ rules: { id: number; note: string; enabled: boolean }[] }>(page, '/rules');
    const rule = result.rules.find((entry) => entry.note === 'qa-rule-ui')!;
    await page.getByRole('button', { name: 'Edit rule #' + rule.id, exact: true }).click();
    dialog = page.getByRole('dialog', { name: 'Edit Error Rule' });
    await dialog.getByLabel('Note', { exact: true }).fill('qa-rule-ui-edited');
    await dialog.getByRole('button', { name: 'Save Rule', exact: true }).click();
    await expect(dialog).toBeHidden();
    await action(page, 'rule #' + rule.id, 'Disable rule');
    await expect(page.getByRole('row').filter({ hasText: 'qa-rule-ui-edited' })).toContainText('Disabled');
    await action(page, 'rule #' + rule.id, 'Enable rule');
    await page.getByLabel('HTTP status', { exact: true }).fill('499');
    await page.getByLabel('Sample response body (JSON or SSE)').fill('qa-rule');
    const classified = page.waitForResponse((response) => new URL(response.url()).pathname === '/api/admin/rules/test');
    await page.getByRole('button', { name: 'Classify Sample' }).click();
    const classification = await (await classified).json();
    expect(classification.rule_id).toBe(rule.id);
    await expect(page.getByRole('status').filter({ hasText: 'Matched rule' })).toContainText('#' + rule.id);
    await expect(page.getByText('Managed in Provider', { exact: true })).toBeVisible();
    await action(page, 'rule #' + rule.id, 'Delete rule');
    await page.getByRole('button', { name: 'Keep rule' }).click();
    await expect(page.getByRole('row').filter({ hasText: 'qa-rule-ui-edited' })).toBeVisible();
    await action(page, 'rule #' + rule.id, 'Delete rule');
    await page.getByRole('button', { name: 'Delete rule', exact: true }).click();
    await expect(page.getByRole('row').filter({ hasText: 'qa-rule-ui-edited' })).toHaveCount(0);
  });

  test('pricing saves precise overrides and synchronizes both catalog sources', async ({ page }) => {
    await signIn(page);
    await page.goto('/#/models');
    await page.getByRole('tab', { name: 'Pricing', exact: true }).click();
    await page.getByRole('button', { name: 'Edit price for ' + model, exact: true }).click();
    const dialog = page.getByRole('dialog', { name: 'Edit price override' });
    await dialog.getByLabel('Input (USD per 1M)', { exact: true }).fill('0.1234');
    await dialog.getByLabel('Output (USD per 1M)', { exact: true }).fill('0');
    await dialog.getByRole('button', { name: 'Save Price', exact: true }).click();
    await expect(dialog).toBeHidden();
    const price = (await adminRead<{ prices: PriceDTO[] }>(page, '/prices')).prices.find((entry) => entry.model === model)!;
    expect(price.override_base.input).toBe(123400);
    expect(price.override_base.output).toBe(0);
    for (const source of ['LiteLLM', 'OpenRouter']) {
      await choose(page, 'Catalog source', source);
      const synced = page.waitForResponse((response) => new URL(response.url()).pathname === '/api/admin/prices/sync');
      await page.getByRole('button', { name: 'Sync Prices Now' }).click();
      const response = await synced;
      expect(response.status()).toBe(200);
      expect((await response.json()).source).toBe(source.toLowerCase());
      await expect(page.getByText(/Syncing…/, { exact: true })).toBeHidden();
    }
    const readback = (await adminRead<{ prices: PriceDTO[] }>(page, '/prices')).prices.find((entry) => entry.model === model)!;
    expect(readback.override_base.input).toBe(123400);
    expect(readback.effective_base.input).toBe(123400);
  });

  test('monitoring ranges, logs controls and details use real relay records', async ({ page }) => {
    await signIn(page);
    const first = await relayChat(page, secret, model);
    expect(first.status()).toBe(200);
    const firstId = first.headers()['x-request-id'];
    // A full history page is required for the gateway to return a cursor.
    for (let index = 0; index < 51; index++) {
      expect((await relayChat(page, secret, model)).status()).toBe(200);
    }
    await expect.poll(async () => (await adminRead<{ logs: LogRowDTO[] }>(page, '/logs?limit=100&model=' + model)).logs.length)
      .toBeGreaterThanOrEqual(52);
    for (const view of ['overview', 'analytics']) {
      await page.goto('/#/' + view);
      const refreshed = page.waitForResponse((response) => new URL(response.url()).pathname === '/api/admin/stats');
      await page.getByRole('button', { name: 'Refresh ' + view, exact: true }).click();
      expect((await (await refreshed).json()).totals.requests).toBeGreaterThan(0);
      const range = page.waitForResponse((response) => {
        const url = new URL(response.url());
        return url.pathname === '/api/admin/stats' && url.searchParams.get('range') === '1h';
      });
      await choose(page, 'Time range', 'Last 1 hour');
      expect((await (await range).json()).totals.requests).toBeGreaterThanOrEqual(52);
      const chart = page.getByRole('region', { name: 'Estimated spend and cache read savings', exact: true });
      await chart.getByRole('button', { name: 'View chart data' }).press('Space');
      await expect(chart.getByRole('table')).toBeVisible();
    }
    // Start a fresh browser document so history is tested independently of the live buffer.
    await page.goto('/#/logs');
    await page.reload();
    await page.getByRole('button', { name: 'Pause live logs' }).click();
    await expect(page.getByRole('button', { name: 'Resume live logs' })).toBeVisible();
    await page.getByRole('button', { name: 'Resume live logs' }).click();
    await choose(page, 'Status', '2xx success');
    await choose(page, 'Provider', providerName);
    await page.getByLabel('Model', { exact: true }).fill(model);
    const filtered = page.waitForResponse((response) => {
      const url = new URL(response.url());
      return url.pathname === '/api/admin/logs' && url.searchParams.get('model') === model
        && url.searchParams.get('provider_id') === String(providerId) && url.searchParams.get('status') === 'ok';
    });
    await page.getByRole('button', { name: 'Apply filters' }).click();
    const { logs, next_before } = await (await filtered).json();
    expect(next_before).toBeTruthy();
    expect(logs.some((row: LogRowDTO) => row.request_id === firstId)).toBe(false);
    const firstRow = page.getByRole('button', { name: 'Show details for ' + firstId, exact: true });
    await expect(firstRow).toHaveCount(0);
    await page.getByRole('button', { name: 'Load older logs' }).click();
    await firstRow.click();
    await expect(page.getByRole('heading', { name: 'Attempts', exact: true }).first()).toBeVisible();
    await expect(page.getByText('Request ID', { exact: true }).first()).toBeVisible();
    for (const name of ['Timing', 'Usage', 'Pricing']) {
      await expect(page.getByRole('region', { name, exact: true })).toBeVisible();
    }
    await page.getByRole('button', { name: 'Clear filters' }).click();
  });

  test('all data surfaces retain populated and long-value layouts at both widths', async ({ page }) => {
    await signIn(page);
    const normal = await relayChat(page, secret, model);
    expect(normal.status()).toBe(200);
    await expect.poll(async () => (await adminRead<{ logs: LogRowDTO[] }>(page, '/logs?model=' + model)).logs.length).toBeGreaterThan(0);
    const capture = async (fixture: string, visible: Record<string, string>) => {
      for (const width of [320, 1440]) {
        await page.setViewportSize({ width, height: 900 });
        for (const view of VIEWS) {
          await test.step(`${view} ${fixture} ${width}`, async () => {
            await page.goto('/#/' + view);
            if (view === 'backup') {
              await page.getByRole('button', { name: 'Run maintenance' }).click();
            }
            await expect(page.getByRole('main').getByText(visible[view], { exact: true }).filter({ visible: true }).first()).toBeVisible();
            await expect(page.getByRole('button', { name: PRIMARY_ACTIONS[view], exact: true })).toBeVisible();
            await checkLayout(page, view);
            await page.screenshot({ path: `${OUT}/complete-${view}-${fixture}-${width}.png`, fullPage: true, mask: mask(page) });
          });
        }
      }
    };
    const normalValues = {
      overview: model, analytics: model, logs: model, health: providerName, providers: providerName,
      keys: providerName, routes: 'qa-route', 'gateway-keys': 'qa-client', models: model, rules: 'Managed in Provider',
      settings: 'settings.update', backup: 'Maintenance completed',
    };
    await adminWrite(page, '/settings', { max_attempts: 4 }, 'PUT');
    await capture('populated', normalValues);

    const longProvider = 'qa-' + 'very-long-provider-name-'.repeat(3);
    const longRoute = 'qa-' + 'long-route-name-'.repeat(3);
    const longClient = 'qa-' + 'long-client-name-'.repeat(3);
    const longNote = 'qa-' + 'long-note-'.repeat(15);
    await adminWrite(page, '/providers/' + providerId, {
      name: longProvider, base_url: upstream.url + '/' + 'long/path/'.repeat(12) + 'v1',
      model_map: { [longModel]: model },
    }, 'PUT');
    const current = (await adminRead<{ providers: ProviderDTO[] }>(page, '/providers')).providers.find((entry) => entry.id === providerId)!;
    await adminWrite(page, '/keys/' + current.keys[0].id, { alias: 'qa-' + 'long-key-alias-'.repeat(5) }, 'PUT');
    await adminWrite(page, '/routes/' + routeId, {
      name: longRoute, model_patterns: [model, longModel], provider_ids: [providerId], position: 0,
    }, 'PUT');
    await adminWrite(page, '/rules', {
      provider_id: providerId, priority: 2, status_codes: '499', action: 'CLIENT_ERROR',
      body_regex: 'qa-' + 'long-error-value-'.repeat(10), note: longNote, enabled: true,
    });
    await adminWrite(page, '/prices/override', { model: longModel, base: { input: 250000, output: 1000000 } }, 'PUT');
    await adminWrite(page, '/gateway-keys', { name: longClient, route_id: routeId });
    expect((await relayChat(page, secret, longModel)).status()).toBe(200);
    await expect.poll(async () => (await adminRead<{ logs: LogRowDTO[] }>(page, '/logs?model=' + longModel)).logs.length).toBeGreaterThan(0);
    await capture('long', {
      ...normalValues, overview: longModel, analytics: longModel, logs: longModel,
      health: longProvider, providers: longProvider, keys: longProvider, routes: longRoute,
      'gateway-keys': longClient, models: longModel, rules: longNote,
    });
  });
});
