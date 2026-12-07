#!/usr/bin/env bash
set -euo pipefail

# Consistent online SQLite + JSON configuration backup with 14-day retention
BIN_PATH="${BIN_PATH:-/usr/local/bin/ai-relay-gateway}"
DB_PATH="${DATABASE_PATH:-/var/lib/ai-relay-gateway/gateway.db}"
BACKUP_DIR="${BACKUP_DIR:-/var/lib/ai-relay-gateway/backups}"
KEEP_DAYS="${KEEP_DAYS:-14}"

STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
mkdir -p "${BACKUP_DIR}"

SQLITE_OUT="${BACKUP_DIR}/gateway-${STAMP}.sqlite"
JSON_OUT="${BACKUP_DIR}/config-${STAMP}.json"

"${BIN_PATH}" backup --database "${DB_PATH}" --output "${SQLITE_OUT}"
"${BIN_PATH}" backup --database "${DB_PATH}" --output "${JSON_OUT}" --json
chmod 600 "${SQLITE_OUT}" "${JSON_OUT}"

find "${BACKUP_DIR}" -type f \( -name 'gateway-*.sqlite' -o -name 'config-*.json' \) -mtime +"${KEEP_DAYS}" -delete
echo "Backup complete:"
echo "  SQLite: ${SQLITE_OUT}"
echo "  JSON:   ${JSON_OUT}"
