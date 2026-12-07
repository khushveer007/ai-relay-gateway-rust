#!/usr/bin/env bash
set -euo pipefail

# ==============================================================================
# Interactive Production Installer for AI Relay Gateway (Rust)
# Supports AMD64 & ARM64 Linux servers (Ubuntu, Debian, Oracle Cloud ARM64, etc.)
# ==============================================================================

BIN_PATH="/usr/local/bin/ai-relay-gateway"
CONF_DIR="/etc/ai-relay-gateway"
ENV_FILE="${CONF_DIR}/gateway.env"
DATA_DIR="/var/lib/ai-relay-gateway"
SERVICE_FILE="/etc/systemd/system/ai-relay-gateway.service"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

if [[ "${EUID}" -ne 0 ]]; then
  echo "Please run as root (e.g. sudo ./scripts/install.sh)"
  exit 1
fi

ARCH="$(uname -m)"
echo "==> Detected Linux architecture: ${ARCH}"

# 1. Build or locate binary
if [[ -x "${REPO_ROOT}/target/release/ai-relay-gateway" ]]; then
  echo "==> Using prebuilt release binary at ${REPO_ROOT}/target/release/ai-relay-gateway"
  BUILD_BIN="${REPO_ROOT}/target/release/ai-relay-gateway"
elif command -v cargo >/dev/null 2>&1; then
  echo "==> Building embedded frontend and release binary from source..."
  if command -v npm >/dev/null 2>&1 && [[ -d "${REPO_ROOT}/web" ]]; then
    (cd "${REPO_ROOT}/web" && npm ci --no-audit --no-fund && npm run build)
  fi
  (cd "${REPO_ROOT}" && cargo build --release --bin ai-relay-gateway)
  BUILD_BIN="${REPO_ROOT}/target/release/ai-relay-gateway"
else
  echo "Error: Neither a prebuilt binary nor Rust/Cargo was found."
  echo "Build the binary first or download a release artifact for ${ARCH}."
  exit 1
fi

# 2. Create dedicated system user & directories
if ! id -u gateway >/dev/null 2>&1; then
  useradd --system --home-dir "${DATA_DIR}" --shell /usr/sbin/nologin gateway
fi
mkdir -p "${CONF_DIR}" "${DATA_DIR}" "${DATA_DIR}/backups"
chown -R gateway:gateway "${DATA_DIR}"
chmod 750 "${DATA_DIR}"

install -m 0755 "${BUILD_BIN}" "${BIN_PATH}"
echo "==> Installed ${BIN_PATH}"

# 3. Interactive configuration
read -rp "Listen port [8080]: " INPUT_PORT
PORT="${INPUT_PORT:-8080}"

read -rp "Domain name for automatic HTTPS via Caddy (leave blank for localhost HTTP only): " DOMAIN
if [[ -n "${DOMAIN}" ]]; then
  COOKIE_SECURE="true"
else
  COOKIE_SECURE="false"
fi

echo
while true; do
  read -rsp "Set Admin Dashboard Password (min 8 chars): " ADMIN_PW
  echo
  if [[ ${#ADMIN_PW} -lt 8 ]]; then
    echo "Password must be at least 8 characters."
    continue
  fi
  read -rsp "Confirm Admin Password: " ADMIN_PW_CONFIRM
  echo
  if [[ "${ADMIN_PW}" == "${ADMIN_PW_CONFIRM}" ]]; then
    break
  fi
  echo "Passwords did not match. Try again."
done

echo "==> Generating Argon2id admin password hash and AES-256-GCM encryption key..."
ADMIN_HASH="$(printf '%s\n' "${ADMIN_PW}" | "${BIN_PATH}" hash-password)"
ENCRYPTION_KEY="$(openssl rand -base64 32)"
unset ADMIN_PW ADMIN_PW_CONFIRM

# 4. Write locked-down environment file
umask 077
cat > "${ENV_FILE}" <<EOF
GATEWAY_HOST=127.0.0.1
GATEWAY_PORT=${PORT}
ALLOW_PUBLIC_BIND=false
DATABASE_PATH=${DATA_DIR}/gateway.db
DB_MAX_CONNECTIONS=16
ENCRYPTION_KEY=${ENCRYPTION_KEY}
ADMIN_PASSWORD_HASH=${ADMIN_HASH}
SESSION_TTL_SECS=604800
COOKIE_SECURE=${COOKIE_SECURE}
TRUST_PROXY_HEADERS=true
ALLOW_PRIVATE_UPSTREAMS=false
LOG_FORMAT=json
RUST_LOG=info,ai_relay_gateway=info,tower_http=info,sqlx=warn
EOF
chown root:gateway "${ENV_FILE}"
chmod 640 "${ENV_FILE}"
echo "==> Wrote secrets to ${ENV_FILE} (0640 root:gateway)"

# 5. Apply SQLite migrations
sudo -u gateway "${BIN_PATH}" migrate --database "${DATA_DIR}/gateway.db"

# 6. Install & start systemd unit
install -m 0644 "${REPO_ROOT}/deploy/ai-relay-gateway.service" "${SERVICE_FILE}"
systemctl daemon-reload
systemctl enable --now ai-relay-gateway.service

# 7. Optional Caddy setup
if [[ -n "${DOMAIN}" ]] && command -v caddy >/dev/null 2>&1; then
  echo "==> Configuring Caddy reverse proxy for https://${DOMAIN}..."
  cat > /etc/caddy/Caddyfile <<EOF
${DOMAIN} {
	encode zstd gzip
	reverse_proxy 127.0.0.1:${PORT} {
		flush_interval -1
		header_up X-Real-IP {remote_host}
	}
}
EOF
  systemctl reload caddy || systemctl restart caddy
fi

# 8. Verify health
sleep 2
if curl -fsS "http://127.0.0.1:${PORT}/readyz" >/dev/null; then
  echo
  echo "=================================================================="
  echo "AI Relay Gateway is running and ready!"
  if [[ -n "${DOMAIN}" ]]; then
    echo "Dashboard URL: https://${DOMAIN}"
  else
    echo "Dashboard URL: http://127.0.0.1:${PORT}"
  fi
  echo "Service logs:  journalctl -u ai-relay-gateway -f"
  echo "=================================================================="
else
  echo "Warning: service started but /readyz check failed. Inspect logs:"
  echo "  journalctl -u ai-relay-gateway -n 50 --no-pager"
  exit 1
fi
