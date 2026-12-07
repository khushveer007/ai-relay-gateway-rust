#!/usr/bin/env bash
set -euo pipefail

# ==============================================================================
# Safe Upgrade Script for AI Relay Gateway (Rust)
# Creates an online SQLite backup before replacing the binary and restarting.
# ==============================================================================

BIN_PATH="/usr/local/bin/ai-relay-gateway"
DATA_DIR="/var/lib/ai-relay-gateway"
DB_PATH="${DATA_DIR}/gateway.db"
BACKUP_DIR="${DATA_DIR}/backups"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

if [[ "${EUID}" -ne 0 ]]; then
  echo "Please run as root (e.g. sudo ./scripts/upgrade.sh)"
  exit 1
fi

STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
mkdir -p "${BACKUP_DIR}"

if [[ -f "${DB_PATH}" ]] && [[ -x "${BIN_PATH}" ]]; then
  echo "==> Backing up SQLite database before upgrade..."
  sudo -u gateway "${BIN_PATH}" backup --database "${DB_PATH}" --output "${BACKUP_DIR}/pre-upgrade-${STAMP}.sqlite"
fi

echo "==> Building updated frontend and Rust release binary..."
if [[ -d "${REPO_ROOT}/web" ]]; then
  (cd "${REPO_ROOT}/web" && npm ci --no-audit --no-fund && npm run typecheck && npm run build)
fi
(cd "${REPO_ROOT}" && cargo build --release --bin ai-relay-gateway)

echo "==> Installing new binary atomically..."
install -m 0755 "${REPO_ROOT}/target/release/ai-relay-gateway" "${BIN_PATH}.new"
mv -f "${BIN_PATH}.new" "${BIN_PATH}"

echo "==> Applying any new SQLite migrations..."
sudo -u gateway "${BIN_PATH}" migrate --database "${DB_PATH}"

echo "==> Restarting ai-relay-gateway service..."
systemctl restart ai-relay-gateway.service
sleep 2

PORT="$(grep -E '^GATEWAY_PORT=' /etc/ai-relay-gateway/gateway.env 2>/dev/null | cut -d= -f2 || echo 8080)"
curl -fsS "http://127.0.0.1:${PORT}/readyz"
echo
echo "==> Upgrade complete and /readyz verified."
