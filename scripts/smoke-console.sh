#!/usr/bin/env bash
# Console smoke: embedded SPA, assets, admin login/session and SSE from the gateway alone.
# Usage: BASE_URL=http://127.0.0.1:PORT ADMIN_PASSWORD=<secret> [DIST_DIR=web/dist] bash scripts/smoke-console.sh
# Never prints cookies, passwords or CSRF values.
set -euo pipefail
: "${BASE_URL:?BASE_URL required}" "${ADMIN_PASSWORD:?ADMIN_PASSWORD required}"
DIST_DIR=${DIST_DIR:-web/dist}
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
fail() { echo "FAIL: $*"; exit 1; }
status() { curl -s -o "$T/body" -D "$T/hdr" -w '%{http_code}' "$@"; }
ctype() { grep -i '^content-type:' "$T/hdr" | tr -d '\r' | cut -d' ' -f2- | tr 'A-Z' 'a-z'; }

[ "$(status "$BASE_URL/")" = 200 ] || fail '/ not 200'
ctype | grep -q '^text/html' || fail '/ not text/html'
cp "$T/body" "$T/index.html"
mapfile -t ASSETS < <(grep -oE '/assets/[A-Za-z0-9._-]+\.(js|css)' "$T/index.html" | sort -u)
[ "${#ASSETS[@]}" -gt 0 ] || fail 'no asset references in /'
for a in "${ASSETS[@]}"; do
  [ -f "$DIST_DIR$a" ] || fail "$a not in $DIST_DIR/assets"
  [ "$(status "$BASE_URL$a")" = 200 ] || fail "$a not 200"
  case "$a" in
    *.js) ctype | grep -qE '^(text|application)/javascript' || fail "$a wrong content type" ;;
    *.css) ctype | grep -q '^text/css' || fail "$a wrong content type" ;;
  esac
  echo "ok asset $a"
done

[ "$(status "$BASE_URL/overview")" = 200 ] && cmp -s "$T/body" "$T/index.html" || fail '/overview does not serve index.html'
echo 'ok spa fallback'
[ "$(status "$BASE_URL/assets/nope.js")" = 404 ] || fail '/assets/nope.js not 404'
echo 'ok missing asset 404'

JAR="$T/jar"
BODY=$(python3 -c 'import json,os;print(json.dumps({"password":os.environ["ADMIN_PASSWORD"]}))')
[ "$(status -c "$JAR" -H 'content-type: application/json' --data-binary @- "$BASE_URL/api/admin/login" <<<"$BODY")" = 200 ] || fail 'login not 200'
grep -q '"ok":true' "$T/body" || fail 'login not ok'
echo 'ok login'
[ "$(status -b "$JAR" "$BASE_URL/api/admin/session")" = 200 ] && grep -q '"ok":true' "$T/body" || fail 'session not authenticated'
echo 'ok session'

# Server keepalive is 15s (src/admin/ops.rs) with no initial event, so wait 17s; curl exit 28 at --max-time is expected.
curl -sN -b "$JAR" -D "$T/hdr" -o "$T/sse" --max-time 17 "$BASE_URL/api/admin/events" || [ $? -eq 28 ] || fail 'events request failed'
ctype | grep -q '^text/event-stream' || fail 'events not text/event-stream'
grep -qE '^(data|event|id):|^:' "$T/sse" || fail 'no event or keepalive within 17s'
echo 'ok sse'
echo PASS
