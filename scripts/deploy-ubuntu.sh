#!/usr/bin/env bash
set -euo pipefail

# Standalone Ubuntu 22.04/24.04 installer (AMD64 and ARM64), including curl | sudo bash.
die() { echo "$1"; exit 1; }
install_packages() { apt-get update -qq; apt-get install -y -qq "$@" >/dev/null; }
banner() { echo "$RULE"; echo "  $1"; echo "$RULE"; }

REPO_URL="${REPO_URL:-https://github.com/khushveer007/ai-relay-gateway-rust.git}"
INSTALL_DIR="${INSTALL_DIR:-/opt/ai-relay-gateway}"

RULE="=================================================================="
(( EUID == 0 )) || die "Please run as root: curl -fsSL https://raw.githubusercontent.com/khushveer007/ai-relay-gateway-rust/main/scripts/deploy-ubuntu.sh | sudo bash"
# Read from the terminal when the script itself comes through stdin.
TTY=/dev/tty
[[ -r "$TTY" ]] || die "Error: interactive terminal (/dev/tty) not available."
banner "AI Relay Gateway (Rust) — Ubuntu One-Command Installer"
echo "==> Architecture: $(uname -m)"
echo "==> Ensuring base packages (git, curl, openssl)..."
install_packages git curl openssl ca-certificates
if ! command -v docker >/dev/null 2>&1; then
  echo "==> Installing Docker Engine..."
  curl -fsSL https://get.docker.com | sh
  systemctl enable --now docker
fi

if ! docker compose version >/dev/null 2>&1; then
  echo "==> Installing Docker Compose plugin..."
  install_packages docker-compose-plugin
fi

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

# HTTPS uses either a generated sslip.io name or a custom domain.
PUBLIC_IP="$(curl -4fsS --max-time 5 https://ifconfig.me 2>/dev/null || curl -4fsS --max-time 5 https://api.ipify.org 2>/dev/null || true)"
PUBLIC_IP="$(echo "${PUBLIC_IP}" | tr -d '[:space:]')"
SSLIP_DOMAIN="${PUBLIC_IP:+${PUBLIC_IP//./-}.sslip.io}"
echo
echo "How would you like to access the Admin Dashboard & API?"
echo "  1) Free Automatic HTTPS without a domain (${SSLIP_DOMAIN:-sslip.io}) [Recommended]"
echo "  2) Custom Domain with Automatic HTTPS (Caddy + Let's Encrypt)"
echo "  3) Direct Public IP over HTTP (http://${PUBLIC_IP:-YOUR_IP}:8080)"
echo
read -rp "Choose option [1]: " MODE < "$TTY"
MODE="${MODE:-1}"; COOKIE_SECURE=true
case "$MODE" in
  1)
    [[ -n "$PUBLIC_IP" ]] || read -rp "Could not auto-detect IPv4. Enter your server public IPv4: " PUBLIC_IP < "$TTY"
    GATEWAY_DOMAIN="${PUBLIC_IP//./-}.sslip.io" ;;
  2)
    read -rp "Enter your domain (e.g. gateway.example.com): " GATEWAY_DOMAIN < "$TTY"
    [[ -n "$GATEWAY_DOMAIN" ]] || die "Error: domain cannot be empty." ;;
  3) COOKIE_SECURE=false; GATEWAY_DOMAIN=localhost ;;
  *) die "Invalid option: ${MODE}" ;;
esac
DASHBOARD_URL="https://${GATEWAY_DOMAIN}"
if [[ "$MODE" == 3 ]]; then DASHBOARD_URL="http://${PUBLIC_IP:-YOUR_SERVER_IP}:8080"; fi

PRESERVE_ENV="n"
if [[ -f "${INSTALL_DIR}/.env" ]]; then
  read -rp "Existing .env found. Keep existing secrets & password? [Y/n]: " PRESERVE_ENV < "${TTY}"
  PRESERVE_ENV="${PRESERVE_ENV:-y}"
fi

echo
echo "==> Building AI Relay Gateway Docker image (this takes a few minutes the first time)..."
docker compose build gateway

if [[ "${PRESERVE_ENV,,}" != "y" ]]; then
  echo
  while true; do
    read -rsp "Set Admin Dashboard Password (min 8 chars): " ADMIN_PW < "$TTY"; echo
    if (( ${#ADMIN_PW} < 8 )); then echo "Password must be at least 8 characters."; continue; fi
    read -rsp "Confirm Admin Password: " ADMIN_PW_CONFIRM < "$TTY"; echo
    [[ "$ADMIN_PW" == "$ADMIN_PW_CONFIRM" ]] && break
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
  sed -i "s|^GATEWAY_DOMAIN=.*|GATEWAY_DOMAIN=${GATEWAY_DOMAIN}|" "${INSTALL_DIR}/.env" || true
  sed -i "s|^COOKIE_SECURE=.*|COOKIE_SECURE=${COOKIE_SECURE}|" "${INSTALL_DIR}/.env" || true
fi

# Expose port 8080 directly only for HTTP mode.
rm -f "${INSTALL_DIR}/docker-compose.override.yml"
if [[ "$MODE" == 3 ]]; then
  cat > "${INSTALL_DIR}/docker-compose.override.yml" <<EOF
services:
  gateway:
    ports: !override
      - "8080:8080"
EOF
fi

if command -v ufw >/dev/null 2>&1 && ufw status | grep -q "Status: active"; then
  if [[ "$MODE" == 3 ]]; then
    echo "==> Allowing port 8080 in UFW..."; ufw allow 8080/tcp >/dev/null
  else
    echo "==> Allowing ports 80 and 443 in UFW..."
    for port in 80 443; do ufw allow "$port/tcp" >/dev/null; done
  fi
fi

echo "==> Starting AI Relay Gateway..."
if [[ "$MODE" == 3 ]]; then docker compose up -d; else docker compose --profile https up -d; fi
echo -n "==> Waiting for gateway /readyz..."
for attempt in {1..30}; do
  if docker compose exec -T gateway curl -fsS http://127.0.0.1:8080/readyz >/dev/null 2>&1; then break; fi
  echo -n "."; sleep 1
  if (( attempt == 30 )); then
    echo
    echo "Warning: gateway container started but /readyz did not respond yet."
    die "Inspect logs with: cd ${INSTALL_DIR} && docker compose logs --tail=50"
  fi
done
echo; echo
banner "AI Relay Gateway is LIVE!"
echo "  Dashboard Website:  ${DASHBOARD_URL}"
echo "  Anthropic Base URL: ${DASHBOARD_URL}"
echo "  OpenAI Base URL:    ${DASHBOARD_URL}/v1"
echo
echo "  Useful commands (run in ${INSTALL_DIR}):"
echo "    docker compose logs -f          # live logs"
echo "    docker compose restart          # restart gateway"
echo "    ./scripts/deploy-ubuntu.sh      # pull updates & redeploy"
echo
if [[ "$MODE" == 3 ]]; then
  echo "  Note: Make sure port 8080 is open in your VPS cloud firewall."
else
  echo "  Note: Make sure ports 80 & 443 are open in your VPS cloud firewall"
  echo "        (e.g. Oracle Cloud VCN Security List / AWS Security Group)."
fi
echo "$RULE"
