#!/usr/bin/env bash
set -euo pipefail

die() { echo "$1"; exit 1; }
service_active() { command -v systemctl >/dev/null 2>&1 && systemctl is-active --quiet ai-relay-gateway.service; }
(( $# )) || die "Usage: $0 <backup.json | backup.sqlite>"
INPUT=$1
BIN_PATH="${BIN_PATH:-/usr/local/bin/ai-relay-gateway}"
DB_PATH="${DATABASE_PATH:-/var/lib/ai-relay-gateway/gateway.db}"
[[ -f "$INPUT" ]] || die "Error: backup file not found: ${INPUT}"

case "$INPUT" in
  *.json)
    echo "==> Restoring portable JSON config bundle into ${DB_PATH}..."
    "$BIN_PATH" restore --database "$DB_PATH" --input "$INPUT"
    echo "==> Reloading service if systemd is active..."
    if service_active; then systemctl restart ai-relay-gateway.service; fi ;;
  *.sqlite|*.db)
    echo "==> Stopping service for raw SQLite database replacement..."
    RESTART=0
    if service_active; then systemctl stop ai-relay-gateway.service; RESTART=1; fi
    cp -f "$INPUT" "$DB_PATH"
    rm -f "${DB_PATH}-wal" "${DB_PATH}-shm"
    if id -u gateway >/dev/null 2>&1; then chown gateway:gateway "$DB_PATH"; fi
    if (( RESTART )); then systemctl start ai-relay-gateway.service; fi
    echo "==> SQLite database restored." ;;
  *) die "Error: unsupported backup extension (expected .json, .sqlite, or .db)" ;;
esac
