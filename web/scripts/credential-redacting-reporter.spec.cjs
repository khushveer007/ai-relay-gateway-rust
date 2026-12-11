const assert = require('node:assert/strict');
const { mkdtempSync, readFileSync, rmSync, writeFileSync } = require('node:fs');
const { tmpdir } = require('node:os');
const { join } = require('node:path');
const { spawnSync } = require('node:child_process');
const { test } = require('node:test');
const CredentialRedactingReporter = require('../e2e/credential-redacting-reporter.cjs');

test('redacts passwords from failed Playwright fill actions before writing the JSON report', () => {
  const password = 'report-fixture-password-9e36b1';
  const previousPassword = process.env.ADMIN_PASSWORD;
  const reportDirectory = mkdtempSync(join(tmpdir(), 'playwright-report-'));
  const reportPath = join(reportDirectory, 'results.json');
  const projectDirectory = join(__dirname, '..');
  const configPath = join(reportDirectory, 'playwright.config.cjs');
  const specPath = join(reportDirectory, 'failure.spec.cjs');

  const config = {
    testDir: reportDirectory,
    testMatch: 'failure.spec.cjs',
    reporter: [
      ['json', { outputFile: reportPath }],
      [join(projectDirectory, 'e2e/credential-redacting-reporter.cjs'), { outputFile: reportPath }],
    ],
    outputDir: join(reportDirectory, 'artifacts'),
    workers: 1,
  };

  try {
    process.env.ADMIN_PASSWORD = password;
    writeFileSync(configPath, 'module.exports = ' + JSON.stringify(config) + ';');
    writeFileSync(
      specPath,
      `const { test } = require(${JSON.stringify(join(projectDirectory, 'node_modules/@playwright/test'))});
test('failed password fill', async ({ page }) => {
  await page.setContent('<input type="password" disabled>');
  await page.locator('input[type=password]').fill(process.env.ADMIN_PASSWORD, { timeout: 100 });
});`,
    );

    const run = spawnSync(process.execPath, [
      join(projectDirectory, 'node_modules/@playwright/test/cli.js'),
      'test',
      '--config',
      configPath,
    ], { cwd: projectDirectory, env: process.env, encoding: 'utf8', timeout: 30_000 });
    assert.equal(run.status, 1, 'the forced Playwright fill should fail before it is reported');

    const report = readFileSync(reportPath, 'utf8');
    assert.equal(report.includes(password), false);
    assert.match(report, /\[REDACTED\]/);
  } finally {
    if (previousPassword === undefined) delete process.env.ADMIN_PASSWORD;
    else process.env.ADMIN_PASSWORD = previousPassword;
    rmSync(reportDirectory, { recursive: true, force: true });
  }
});
