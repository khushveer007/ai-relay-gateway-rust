const { existsSync, readFileSync, writeFileSync } = require('node:fs');
const { resolve } = require('node:path');

class CredentialRedactingReporter {
  constructor(options = {}) {
    this.reportPath = resolve(process.cwd(), options.outputFile ?? 'e2e-results/results.json');
  }

  onExit() {
    const password = process.env.ADMIN_PASSWORD;
    if (!password || !existsSync(this.reportPath)) return;

    const report = readFileSync(this.reportPath, 'utf8');
    const redactedReport = report.split(password).join('[REDACTED]');
    if (redactedReport !== report) writeFileSync(this.reportPath, redactedReport);
  }
}

module.exports = CredentialRedactingReporter;
