#!/usr/bin/env bash
# Post-deploy smoke checks (task 16.4; Req 13.2, 13.5, 13.6, 13.7, 13.11,
# 14.1, 14.10, 9.6). Prints PASS/FAIL/SKIP per check; exits 1 on any FAIL.
#
# Environment:
#   BASE_URL            site origin (default https://anirab.com)
#   WWW_URL             www origin (default https://www.<BASE_URL host>)
#   MCP_URL             MCP endpoint (default $BASE_URL/mcp)
#   SKIP_TLS_CHECKS=1   skip HTTP->HTTPS and www->apex redirects
#   SKIP_HEADER_CHECKS=1 skip CloudFront security headers
#   SKIP_SITE_CHECKS=1  skip page/404/prices checks (only run /mcp)
#   SKIP_MCP_CHECKS=1   skip /mcp checks
# For a plain-http BASE_URL (local runs) TLS and header checks default to skipped.
#
# Local example:
#   BASE_URL=http://127.0.0.1:4173 MCP_URL=http://127.0.0.1:8787/mcp ./e2e/smoke.sh
set -euo pipefail

BASE_URL="${BASE_URL:-https://anirab.com}"
BASE_URL="${BASE_URL%/}"
HOST="${BASE_URL#*://}"
HOST="${HOST%%/*}"
WWW_URL="${WWW_URL:-https://www.${HOST}}"
WWW_URL="${WWW_URL%/}"
MCP_URL="${MCP_URL:-${BASE_URL}/mcp}"
if [[ "$BASE_URL" == http://* ]]; then
  SKIP_TLS_CHECKS="${SKIP_TLS_CHECKS:-1}"
  SKIP_HEADER_CHECKS="${SKIP_HEADER_CHECKS:-1}"
fi
SKIP_TLS_CHECKS="${SKIP_TLS_CHECKS:-0}"
SKIP_HEADER_CHECKS="${SKIP_HEADER_CHECKS:-0}"
SKIP_SITE_CHECKS="${SKIP_SITE_CHECKS:-0}"
SKIP_MCP_CHECKS="${SKIP_MCP_CHECKS:-0}"

EXPECTED_HSTS="max-age=63072000; includeSubDomains; preload"
# Production policy on Cloudflare (edge/src/http.ts), which also allows the
# Cloudflare Web Analytics beacon. Override for other deployments.
EXPECTED_CSP="${EXPECTED_CSP:-default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self' 'wasm-unsafe-eval' https://static.cloudflareinsights.com; connect-src 'self' https://cloudflareinsights.com; frame-ancestors 'none'; base-uri 'self'}"
RENDERER_URI="ui://train-atlas/renderer"
RENDERER_MIME="text/html;profile=mcp-app"
EXPECTED_TOOLS=5

command -v curl >/dev/null || { echo "smoke: curl is required" >&2; exit 2; }
JSON="${SMOKE_JSON:-}" # optional override: jq or node
if [[ -n $JSON ]]; then command -v "$JSON" >/dev/null || { echo "smoke: $JSON not found" >&2; exit 2; }
elif command -v jq >/dev/null; then JSON=jq
elif command -v node >/dev/null; then JSON=node
else echo "smoke: jq or node is required" >&2; exit 2; fi

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
CURL=(curl -sS --max-time 20)
failures=0

pass() { printf 'PASS  %s\n' "$1"; }
fail() { printf 'FAIL  %s: %s\n' "$1" "$2"; failures=$((failures + 1)); }
skip() { printf 'SKIP  %s (%s)\n' "$1" "$2"; }

# json FILE JQ_EXPR JS_EXPR -> prints the value ("" on error). JS_EXPR sees `d`.
json() {
  if [[ $JSON == jq ]]; then
    jq -r "$2 // empty" "$1" 2>/dev/null || true
  else
    node -e 'const fs=require("fs");try{const d=JSON.parse(fs.readFileSync(process.argv[1],"utf8"));const v=(new Function("d","return ("+process.argv[2]+")"))(d);if(v!==undefined&&v!==null)process.stdout.write(String(v))}catch(e){}' "$1" "$3" || true
  fi
}

# header FILE NAME -> value of the last header NAME (case-insensitive).
header() {
  awk -v n="$(printf '%s' "$2" | tr '[:upper:]' '[:lower:]')" '
    { sub(/\r$/, "") }
    { i = index($0, ":"); if (i > 0 && tolower(substr($0, 1, i - 1)) == n) { v = substr($0, i + 1); sub(/^[ \t]+/, "", v); out = v } }
    END { print out }' "$1"
}

# fetch NAME URL [curl args...] -> sets CODE; headers in $TMP/NAME.h, body in $TMP/NAME.b
fetch() {
  local name="$1" url="$2"; shift 2
  CODE="$("${CURL[@]}" -o "$TMP/$name.b" -D "$TMP/$name.h" -w '%{http_code}' "$@" "$url" 2>"$TMP/$name.err")" || CODE="000"
}

# ---- Req 13.6: HTTP -> HTTPS ----
if [[ $SKIP_TLS_CHECKS == 1 ]]; then
  skip "http -> https redirect" "SKIP_TLS_CHECKS"
  skip "www -> apex redirect" "SKIP_TLS_CHECKS"
else
  fetch http "http://${HOST}/"
  loc="$(header "$TMP/http.h" location)"
  if [[ $CODE =~ ^30[18]$ && $loc == "https://${HOST}/"* ]]; then pass "http -> https redirect ($CODE)"
  else fail "http -> https redirect" "status $CODE, location '$loc'"; fi

  # ---- Req 13.5: www -> apex with path and query ----
  fetch www "${WWW_URL}/country/jp?x=1&y=2"
  loc="$(header "$TMP/www.h" location)"
  want="https://${HOST}/country/jp?x=1&y=2"
  if [[ $CODE == 301 && $loc == "$want" ]]; then pass "www -> apex redirect keeps path and query"
  else fail "www -> apex redirect" "status $CODE, location '$loc', want 301 '$want'"; fi
fi

# ---- Req 13.2, 13.7, 13.11, 9.6: site pages and headers ----
if [[ $SKIP_SITE_CHECKS == 1 ]]; then
  skip "site checks" "SKIP_SITE_CHECKS"
else
  fetch home "${BASE_URL}/"
  if [[ $CODE == 200 ]]; then pass "GET / -> 200"; else fail "GET /" "status $CODE $(cat "$TMP/home.err")"; fi

  if [[ $SKIP_HEADER_CHECKS == 1 ]]; then
    skip "security headers" "SKIP_HEADER_CHECKS"
  else
    check_header() {
      local got; got="$(header "$TMP/home.h" "$1")"
      if [[ $got == "$2" ]]; then pass "header $1"; else fail "header $1" "got '$got', want '$2'"; fi
    }
    check_header Strict-Transport-Security "$EXPECTED_HSTS"
    check_header Content-Security-Policy "$EXPECTED_CSP"
    check_header X-Content-Type-Options nosniff
    check_header Referrer-Policy strict-origin-when-cross-origin
    check_header X-Frame-Options DENY
  fi

  fetch country "${BASE_URL}/country/jp"
  if [[ $CODE == 200 ]]; then pass "GET /country/jp -> 200"; else fail "GET /country/jp" "status $CODE"; fi

  fetch missing "${BASE_URL}/smoke-no-such-page-$RANDOM"
  ctype="$(header "$TMP/missing.h" content-type)"
  if [[ $CODE == 404 && $ctype == text/html* ]] && grep -qi '<html' "$TMP/missing.b"; then pass "unknown path -> 404 HTML"
  else fail "unknown path" "status $CODE, content-type '$ctype'"; fi

  fetch prices "${BASE_URL}/data/prices.json"
  ctype="$(header "$TMP/prices.h" content-type)"
  ver="$(json "$TMP/prices.b" '.schema_version' 'd.schema_version')"
  if [[ $CODE == 200 && $ctype == application/json* && $ver == 1 ]]; then pass "GET /data/prices.json -> 200 JSON, schema_version 1"
  else fail "GET /data/prices.json" "status $CODE, content-type '$ctype', schema_version '$ver'"; fi
fi

# ---- Req 14.1, 14.10: MCP over Streamable HTTP ----
if [[ $SKIP_MCP_CHECKS == 1 ]]; then
  skip "mcp checks" "SKIP_MCP_CHECKS"
else
  mcp() { # mcp NAME JSON_BODY
    fetch "$1" "$MCP_URL" -X POST \
      -H 'Content-Type: application/json' \
      -H 'Accept: application/json, text/event-stream' \
      --data "$2"
  }
  mcp init '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"smoke","version":"1.0.0"}}}'
  name="$(json "$TMP/init.b" '.result.serverInfo.name' 'd.result.serverInfo.name')"
  if [[ $CODE == 200 && -n $name ]]; then pass "POST /mcp initialize -> serverInfo '$name'"
  else fail "POST /mcp initialize" "status $CODE, body: $(head -c 300 "$TMP/init.b" 2>/dev/null)$(cat "$TMP/init.err")"; fi

  mcp tools '{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}'
  count="$(json "$TMP/tools.b" '.result.tools | length' 'd.result.tools.length')"
  linked="$(json "$TMP/tools.b" "[.result.tools[] | select(._meta.\"openai/outputTemplate\" == \"$RENDERER_URI\")] | length" \
    "d.result.tools.filter(t => t._meta && t._meta['openai/outputTemplate'] === '$RENDERER_URI').length")"
  if [[ $CODE == 200 && $count == "$EXPECTED_TOOLS" ]]; then pass "tools/list -> $count tools"
  else fail "tools/list" "status $CODE, tools '$count', want $EXPECTED_TOOLS"; fi
  if [[ $linked == "$count" && -n $count ]]; then pass "every tool references $RENDERER_URI"
  else fail "tools reference renderer" "$linked of $count tools reference $RENDERER_URI"; fi

  mcp res "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"resources/read\",\"params\":{\"uri\":\"$RENDERER_URI\"}}"
  mime="$(json "$TMP/res.b" '.result.contents[0].mimeType' 'd.result.contents[0].mimeType')"
  size="$(json "$TMP/res.b" '.result.contents[0].text | length' 'd.result.contents[0].text.length')"
  if [[ $CODE == 200 && $mime == "$RENDERER_MIME" && ${size:-0} -gt 0 ]]; then pass "resources/read $RENDERER_URI -> $mime ($size chars)"
  else fail "resources/read $RENDERER_URI" "status $CODE, mimeType '$mime', size '${size:-0}'"; fi
fi

if (( failures > 0 )); then
  echo "smoke: $failures check(s) failed against $BASE_URL" >&2
  exit 1
fi
echo "smoke: all checks passed against $BASE_URL"
