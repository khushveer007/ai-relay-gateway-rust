#!/usr/bin/env bash
set -euo pipefail

# Restore AI Relay Gateway from either a .json config bundle or a .sqlite database snapshot
if [[ $# -lt 1 ]]; then
  echo "Usage: $0 <backup.json | backup.sqlite>"
  exit 1
fi

INPUT="$1"
BIN_PATH="${BIN_PATH:-/usr/local/bin/ai-relay-gateway}"
DB_PATH="${DATABASE_PATH:-/var/lib/ai-relay-gateway/gateway.db}"

if [[ ! -f "${INPUT}" ]]; then
  echo "Error: backup file not found: ${INPUT}"
  exit 1
fi

if [[ "${INPUT}" == *.json ]]; then
  echo "==> Restoring portable JSON config bundle into ${DB_PATH}..."
  "${BIN_PATH}" restore --database "${DB_PATH}" --input "${INPUT}"
  echo "==> Reloading service if systemd is active..."
  if command -v systemctl >/dev/null 2>&1 && systemctl is-active --quiet ai-relay-gateway.service; then
    systemctl restart ai-relay-gateway.service
  fi
elif [[ "${INPUT}" == *.sqlite ]] || [[ "${INPUT}" == *.db ]]; then
  echo "==> Stopping service for raw SQLite database replacement..."
  RESTART=0
  if command -v systemctl >/dev/null 2>&1 && systemctl is-active --quiet ai-relay-gateway.service; then
    systemctl stop ai-relay-gateway.service
    RESTART=1
  fi
  cp -f "${INPUT}" "${DB_PATH}"
  rm -f "${DB_PATH}-wal" "${DB_PATH}-shm"
  if id -u gateway >/dev/null 2>&1; then
    chown gateway:gateway "${DB_PATH}"
  fi
  if [[ "${RESTART}" -eq 1 ]]; then
    systemctl start ai-relay-gateway.service
  fi
  echo "==> SQLite database restored."
else
  echo "Error: unsupported backup extension (expected .json, .sqlite, or .db)"
  exit 1
fi
