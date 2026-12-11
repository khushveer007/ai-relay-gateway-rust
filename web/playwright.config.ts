import { randomBytes } from 'node:crypto';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { defineConfig } from '@playwright/test';

if (!process.env.ADMIN_PASSWORD) throw new Error('ADMIN_PASSWORD env required (never commit it)');
const PORT = Number(process.env.E2E_PORT ?? 18765);
const DB_DIR = mkdtempSync(join(tmpdir(), 'relay-e2e-'));

export default defineConfig({
  testDir: 'e2e',
  outputDir: 'e2e-results/artifacts',
  fullyParallel: false,
  workers: 1,
  retries: 0,
  timeout: 60_000,
  reporter: [['list'], ['json', { outputFile: 'e2e-results/results.json' }]],
  use: {
    baseURL: `http://127.0.0.1:${PORT}`,
    trace: 'off',
    screenshot: 'off',
    video: 'off',
  },
  webServer: {
    command: '../target/release/ai-relay-gateway serve',
    url: `http://127.0.0.1:${PORT}/healthz`,
    reuseExistingServer: false,
    timeout: 30_000,
    // ADMIN_PASSWORD is inherited from the shell env (Playwright merges process.env).
    env: {
      GATEWAY_HOST: '127.0.0.1',
      GATEWAY_PORT: String(PORT),
      DATABASE_PATH: join(DB_DIR, 'gw.db'),
      ENCRYPTION_KEY: randomBytes(32).toString('base64'),
      ADMIN_PASSWORD: process.env.ADMIN_PASSWORD,
      COOKIE_SECURE: 'false',
      // Only for the local mock upstream that generates relay traffic.
      ALLOW_PRIVATE_UPSTREAMS: 'true',
    },
  },
});
