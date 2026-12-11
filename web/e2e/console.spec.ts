import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { test, expect, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';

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
  test('populated and long values', async ({ page }) => {
    await signIn(page);
    const name = `${'very-long-provider-name-'.repeat(3)}${width}`;
    const providerId = await seed(page, name, `http://127.0.0.1:9/${'deep/path/'.repeat(12)}v1`);
    try {
      for (const view of ['providers', 'keys', 'routes', 'models', 'health']) {
        await page.goto(`/#/${view}`);
        await page.waitForLoadState('networkidle').catch(() => {});
        await checkLayout(page, view);
        await page.screenshot({ path: `${OUT}/state-${view}-populated-long-${width}.png`, fullPage: true, mask: mask(page) });
      }
    } finally {
      const token = await csrf(page);
      const response = await page.request.delete(`/api/admin/providers/${providerId}`, {
        headers: { 'x-csrf-token': token, 'content-type': 'application/json' },
      });
      expect(response.ok()).toBe(true);
    }
  });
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
    const original = Number(await field.inputValue());
    const next = original >= 40 ? 39 : original + 1;
    await field.fill(String(next));
    await page.getByRole('button', { name: 'Save settings' }).click();
    await expect(page.getByRole('main').getByRole('status').filter({ hasText: 'Settings saved' })).toBeVisible();
    await page.reload();
    await expect(page.getByLabel('Maximum failover attempts')).toHaveValue(String(next));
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
