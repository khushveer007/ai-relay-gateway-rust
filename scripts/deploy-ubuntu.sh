#!/usr/bin/env bash
set -euo pipefail

# ==============================================================================
# One-Command Ubuntu Deployment Script for AI Relay Gateway (Rust)
# Works on fresh Ubuntu 22.04/24.04 (AMD64 & ARM64, including Oracle Cloud ARM64)
# Supports: Free HTTPS (sslip.io, no domain needed), Custom Domain, or Direct IP
# ==============================================================================

REPO_URL="${REPO_URL:-https://github.com/khushveer007/ai-relay-gateway-rust.git}"
INSTALL_DIR="${INSTALL_DIR:-/opt/ai-relay-gateway}"

if [[ "${EUID}" -ne 0 ]]; then
  echo "Please run as root: curl -fsSL https://raw.githubusercontent.com/khushveer007/ai-relay-gateway-rust/main/scripts/deploy-ubuntu.sh | sudo bash"
  exit 1
fi

# Read interactive answers from /dev/tty even when piped through `curl | sudo bash`
TTY="/dev/tty"
if [[ ! -r "${TTY}" ]]; then
  echo "Error: interactive terminal (/dev/tty) not available."
  exit 1
fi

echo "=================================================================="
echo "  AI Relay Gateway (Rust) — Ubuntu One-Command Installer"
echo "=================================================================="
echo "==> Architecture: $(uname -m)"

# 1. Install base packages (git, curl, openssl)
echo "==> Ensuring base packages (git, curl, openssl)..."
apt-get update -qq
apt-get install -y -qq git curl openssl ca-certificates >/dev/null

# 2. Install Docker + Docker Compose plugin if missing
if ! command -v docker >/dev/null 2>&1; then
  echo "==> Installing Docker Engine..."
  curl -fsSL https://get.docker.com | sh
  systemctl enable --now docker
fi

if ! docker compose version >/dev/null 2>&1; then
  echo "==> Installing Docker Compose plugin..."
  apt-get update -qq
  apt-get install -y -qq docker-compose-plugin >/dev/null
fi

# 3. Clone or update repository
if [[ -d "${INSTALL_DIR}/.git" ]]; then
  echo "==> Updating existing installation in ${INSTALL_DIR}..."
  git -C "${INSTALL_DIR}" fetch origin main
  git -C "${INSTALL_DIR}" checkout main
  git -C "${INSTALL_DIR}" pull --ff-only origin main
else
  echo "==> Cloning repository into ${INSTALL_DIR}..."
  git clone --depth 1 "${REPO_URL}" "${INSTALL_DIR}"
fi
cd "${INSTALL_DIR}"

# 4. Detect public IPv4
PUBLIC_IP="$(curl -4fsS --max-time 5 https://ifconfig.me 2>/dev/null || curl -4fsS --max-time 5 https://api.ipify.org 2>/dev/null || true)"
PUBLIC_IP="$(echo "${PUBLIC_IP}" | tr -d '[:space:]')"
if [[ -n "${PUBLIC_IP}" ]]; then
  SSLIP_DOMAIN="${PUBLIC_IP//./-}.sslip.io"
else
  SSLIP_DOMAIN=""
fi

echo
echo "How would you like to access the Admin Dashboard & API?"
if [[ -n "${SSLIP_DOMAIN}" ]]; then
  echo "  1) Free Automatic HTTPS without a domain (${SSLIP_DOMAIN}) [Recommended]"
else
  echo "  1) Free Automatic HTTPS without a domain (sslip.io) [Recommended]"
fi
echo "  2) Custom Domain with Automatic HTTPS (Caddy + Let's Encrypt)"
echo "  3) Direct Public IP over HTTP (http://${PUBLIC_IP:-YOUR_IP}:8080)"
echo
read -rp "Choose option [1]: " MODE < "${TTY}"
MODE="${MODE:-1}"

USE_CADDY="true"
COOKIE_SECURE="true"
GATEWAY_DOMAIN=""
DASHBOARD_URL=""

case "${MODE}" in
  1)
    if [[ -z "${SSLIP_DOMAIN}" ]]; then
      read -rp "Could not auto-detect IPv4. Enter your server public IPv4: " PUBLIC_IP < "${TTY}"
      SSLIP_DOMAIN="${PUBLIC_IP//./-}.sslip.io"
    fi
    GATEWAY_DOMAIN="${SSLIP_DOMAIN}"
    DASHBOARD_URL="https://${GATEWAY_DOMAIN}"
    ;;
  2)
    read -rp "Enter your domain (e.g. gateway.example.com): " GATEWAY_DOMAIN < "${TTY}"
    if [[ -z "${GATEWAY_DOMAIN}" ]]; then
      echo "Error: domain cannot be empty."
      exit 1
    fi
    DASHBOARD_URL="https://${GATEWAY_DOMAIN}"
    ;;
  3)
    USE_CADDY="false"
    COOKIE_SECURE="false"
    GATEWAY_DOMAIN="localhost"
    DASHBOARD_URL="http://${PUBLIC_IP:-YOUR_SERVER_IP}:8080"
    ;;
  *)
    echo "Invalid option: ${MODE}"
    exit 1
    ;;
esac

# 5. Ask for Admin Dashboard password (reuse existing .env if user prefers)
PRESERVE_ENV="n"
if [[ -f "${INSTALL_DIR}/.env" ]]; then
  read -rp "Existing .env found. Keep existing secrets & password? [Y/n]: " PRESERVE_ENV < "${TTY}"
  PRESERVE_ENV="${PRESERVE_ENV:-y}"
fi

# 6. Build Docker image
echo
echo "==> Building AI Relay Gateway Docker image (this takes a few minutes the first time)..."
docker compose build gateway

if [[ "${PRESERVE_ENV,,}" != "y" ]]; then
  echo
  while true; do
    read -rsp "Set Admin Dashboard Password (min 8 chars): " ADMIN_PW < "${TTY}"
    echo
    if [[ ${#ADMIN_PW} -lt 8 ]]; then
      echo "Password must be at least 8 characters."
      continue
    fi
    read -rsp "Confirm Admin Password: " ADMIN_PW_CONFIRM < "${TTY}"
    echo
    if [[ "${ADMIN_PW}" == "${ADMIN_PW_CONFIRM}" ]]; then
      break
    fi
    echo "Passwords did not match. Try again."
  done

  echo "==> Generating Argon2id password hash & AES-256-GCM encryption key..."
  ENCRYPTION_KEY="$(openssl rand -base64 32)"
  ADMIN_PASSWORD_HASH="$(printf '%s\n' "${ADMIN_PW}" | docker run --rm -i ghcr.io/khushveer007/ai-relay-gateway-rust:latest hash-password)"
  unset ADMIN_PW ADMIN_PW_CONFIRM

  umask 077
  cat > "${INSTALL_DIR}/.env" <<EOF
GATEWAY_HOST=0.0.0.0
GATEWAY_PORT=8080
ALLOW_PUBLIC_BIND=true
GATEWAY_DOMAIN=${GATEWAY_DOMAIN}
DATABASE_PATH=/data/gateway.db
DB_MAX_CONNECTIONS=16
ENCRYPTION_KEY='${ENCRYPTION_KEY}'
ADMIN_PASSWORD_HASH='${ADMIN_PASSWORD_HASH}'
SESSION_TTL_SECS=604800
COOKIE_SECURE=${COOKIE_SECURE}
TRUST_PROXY_HEADERS=true
ALLOW_PRIVATE_UPSTREAMS=false
LOG_FORMAT=json
RUST_LOG=info,ai_relay_gateway=info,tower_http=info,sqlx=warn
EOF
  chmod 600 "${INSTALL_DIR}/.env"
  echo "==> Wrote locked-down secrets to ${INSTALL_DIR}/.env"
else
  # Update domain/cookie mode if changed
  sed -i "s|^GATEWAY_DOMAIN=.*|GATEWAY_DOMAIN=${GATEWAY_DOMAIN}|" "${INSTALL_DIR}/.env" || true
  sed -i "s|^COOKIE_SECURE=.*|COOKIE_SECURE=${COOKIE_SECURE}|" "${INSTALL_DIR}/.env" || true
fi

# 7. Configure override file for Direct HTTP mode vs Caddy HTTPS mode
rm -f "${INSTALL_DIR}/docker-compose.override.yml"
if [[ "${USE_CADDY}" == "false" ]]; then
  cat > "${INSTALL_DIR}/docker-compose.override.yml" <<EOF
services:
  gateway:
    ports: !override
      - "8080:8080"
EOF
fi

# 8. Open UFW firewall ports if UFW is active
if command -v ufw >/dev/null 2>&1 && ufw status | grep -q "Status: active"; then
  if [[ "${USE_CADDY}" == "true" ]]; then
    echo "==> Allowing ports 80 and 443 in UFW..."
    ufw allow 80/tcp >/dev/null
    ufw allow 443/tcp >/dev/null
  else
    echo "==> Allowing port 8080 in UFW..."
    ufw allow 8080/tcp >/dev/null
  fi
fi

# 9. Start services
echo "==> Starting AI Relay Gateway..."
if [[ "${USE_CADDY}" == "true" ]]; then
  docker compose --profile https up -d
else
  docker compose up -d
fi

# 10. Wait for readiness check
echo -n "==> Waiting for gateway /readyz..."
READY=0
for _ in $(seq 1 30); do
  if docker compose exec -T gateway curl -fsS http://127.0.0.1:8080/readyz >/dev/null 2>&1; then
    READY=1
    break
  fi
  echo -n "."
  sleep 1
done
echo

if [[ "${READY}" -eq 1 ]]; then
  echo
  echo "=================================================================="
  echo "  AI Relay Gateway is LIVE!"
  echo "=================================================================="
  echo "  Dashboard Website:  ${DASHBOARD_URL}"
  echo "  Anthropic Base URL: ${DASHBOARD_URL}"
  echo "  OpenAI Base URL:    ${DASHBOARD_URL}/v1"
  echo
  echo "  Useful commands (run in ${INSTALL_DIR}):"
  echo "    docker compose logs -f          # live logs"
  echo "    docker compose restart          # restart gateway"
  echo "    ./scripts/deploy-ubuntu.sh      # pull updates & redeploy"
  echo
  if [[ "${USE_CADDY}" == "true" ]]; then
    echo "  Note: Make sure ports 80 & 443 are open in your VPS cloud firewall"
    echo "        (e.g. Oracle Cloud VCN Security List / AWS Security Group)."
  else
    echo "  Note: Make sure port 8080 is open in your VPS cloud firewall."
  fi
  echo "=================================================================="
else
  echo "Warning: gateway container started but /readyz did not respond yet."
  echo "Inspect logs with: cd ${INSTALL_DIR} && docker compose logs --tail=50"
  exit 1
fi
