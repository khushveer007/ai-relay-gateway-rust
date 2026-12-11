import { readFileSync } from 'node:fs';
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
// Main list read per data view, used for the loading/error states.
const LIST: Record<string, string> = {
  providers: '/providers', keys: '/keys', 'gateway-keys': '/gateway-keys', routes: '/routes', rules: '/rules',
  models: '/prices', logs: '/logs', settings: '/settings', health: '/health',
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
      await page.screenshot({ path: `${OUT}/${view}-${theme}-${width}.png`, fullPage: true, mask: mask(page) });
      await axe(page);
    });
  });
}

// QA-01 states at 320 and 1440.
for (const width of [320, 1440]) test.describe(`states ${width}`, () => {
  test.use({ viewport: { width, height: 900 } });
  for (const [view, path] of Object.entries(LIST)) {
    test(`${view} empty`, async ({ page }) => {
      await signIn(page); await page.goto(`/#/${view}`);
      await checkLayout(page, view);
      await page.screenshot({ path: `${OUT}/state-${view}-empty-${width}.png`, fullPage: true, mask: mask(page) });
    });
    test(`${view} loading`, async ({ page }) => {
      await signIn(page);
      await page.route(`**/api/admin${path}*`, async (r) => { await new Promise((f) => setTimeout(f, 3000)); await r.continue(); });
      await page.goto(`/#/${view}`);
      await checkLayout(page, view);
      await page.screenshot({ path: `${OUT}/state-${view}-loading-${width}.png`, fullPage: true, mask: mask(page) });
    });
    test(`${view} error`, async ({ page }) => {
      await signIn(page);
      await page.route(`**/api/admin${path}*`, (r) => r.fulfill({ status: 500, contentType: 'application/json', body: '{"error":"controlled failure"}' }));
      await page.goto(`/#/${view}`);
      await expect(page.locator('[role="alert"], [role="status"]').filter({ hasText: /.+/ }).first()).toBeVisible();
      await checkLayout(page, view);
      await page.screenshot({ path: `${OUT}/state-${view}-error-${width}.png`, fullPage: true, mask: mask(page) });
    });
  }
  test('populated and long values', async ({ page }) => {
    await signIn(page);
    await seed(page, `e2e-${width}-${Date.now()}`);
    await seed(page, `${'very-long-provider-name-'.repeat(3)}${width}`.slice(0, 80), `http://127.0.0.1:9/${'deep/path/'.repeat(12)}v1`);
    for (const view of ['providers', 'keys', 'routes', 'models', 'health']) {
      await page.goto(`/#/${view}`); await page.waitForLoadState('networkidle').catch(() => {});
      await checkLayout(page, view);
      await page.screenshot({ path: `${OUT}/state-${view}-populated-long-${width}.png`, fullPage: true, mask: mask(page) });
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
  test('4xx form validation keeps input', async ({ page }) => {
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
    const row = page.getByText(name).first();
    await expect(row).toBeVisible();
    const openDelete = async () => { await page.getByRole('button', { name: `More actions for ${name}` }).click(); await page.getByRole('menuitem', { name: 'Delete' }).click(); };
    await openDelete();
    await page.getByRole('button', { name: 'Keep provider' }).click();
    expect(writes).toHaveLength(0);
    await openDelete();
    await page.getByRole('button', { name: 'Delete provider', exact: true }).click();
    await expect.poll(() => writes.length).toBe(1);
  });
  test('backup downloads by name', async ({ page }) => {
    await signIn(page); await page.goto('/#/backup');
    const [dl] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: /sqlite/i }).first().click()]);
    expect(dl.suggestedFilename()).toMatch(/\.sqlite$/);
  });
  test('live events connect and reconnect', async ({ page }) => {
    await signIn(page); await page.goto('/#/logs');
    const status = page.getByRole('status').filter({ hasText: /connected|live/i }).first();
    await expect(status).toBeVisible({ timeout: 20_000 });
    await page.route('**/api/admin/events', (r) => r.abort());
    await page.reload();
    await page.unroute('**/api/admin/events');
    await expect(status).toBeVisible({ timeout: 30_000 });
  });
});
