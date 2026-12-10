#!/usr/bin/env bash
# Live checks against the dev machine test Immich (never production) for the "Connect to Immich" design:
#   1. Can a login session token create a scoped API key?
#   2. Which endpoints does a read-only key reach, and which scope do thumbnails need?
#   3. Do the plugin/workflow endpoints exist on this server?
# Prints only HTTP status codes and counts. Never prints the password, token or key.
# The temporary key and the session are removed on exit.
#
# Usage: fill dev/test-account.env, then  bash dev/check-immich-auth.sh
set -euo pipefail
cd "$(dirname "$0")"

BASE="${IMMICH_TEST_URL:-http://localhost:2283}/api"
case "$BASE" in
  http://localhost:*|http://127.0.0.1:*) ;;
  *) echo "Refusing: only runs against a localhost test Immich (got $BASE)"; exit 1 ;;
esac

set -a; . ./test-account.env; set +a
if [ -z "${IMMICH_TEST_EMAIL:-}" ] || [ -z "${IMMICH_TEST_PASSWORD:-}" ]; then
  echo "Fill IMMICH_TEST_EMAIL and IMMICH_TEST_PASSWORD in dev/test-account.env first."; exit 1
fi

WORK="$(mktemp -d "$PWD/.check-tmp.XXXXXX")"; chmod 700 "$WORK"   # inside dev/, removed on exit
TOKEN_H="$WORK/token.h"; KEY_H="$WORK/key.h"
KEY_ID=""

cleanup() {
  if [ -n "$KEY_ID" ]; then
    code=$(curl -s -o /dev/null -w '%{http_code}' -X DELETE -H @"$TOKEN_H" "$BASE/api-keys/$KEY_ID" || true)
    echo "cleanup: delete temp key -> $code"
  fi
  if [ -s "$TOKEN_H" ]; then
    code=$(curl -s -o /dev/null -w '%{http_code}' -X POST -H @"$TOKEN_H" "$BASE/auth/logout" || true)
    echo "cleanup: logout -> $code"
  fi
  rm -rf "$WORK"
}
trap cleanup EXIT

row() { printf '  %-52s %s\n' "$1" "$2"; }
# status <header-file> <method> <path> [json-body]
status() {
  local h="$1" m="$2" p="$3" b="${4:-}"
  if [ -n "$b" ]; then
    curl -s -o /dev/null -w '%{http_code}' -X "$m" -H @"$h" -H 'Content-Type: application/json' --data "$b" "$BASE$p"
  else
    curl -s -o /dev/null -w '%{http_code}' -X "$m" -H @"$h" "$BASE$p"
  fi
}

echo "== Immich $(curl -s "$BASE/server/version" | jq -r '"\(.major).\(.minor).\(.patch)"') at $BASE"

# --- 1. Login ------------------------------------------------------------
jq -n '{email: env.IMMICH_TEST_EMAIL, password: env.IMMICH_TEST_PASSWORD}' \
  | curl -s -X POST -H 'Content-Type: application/json' --data @- "$BASE/auth/login" > "$WORK/login.json"
TOKEN=$(jq -r '.accessToken // empty' "$WORK/login.json")
if [ -z "$TOKEN" ]; then
  echo "Login failed: $(jq -r '.message // "no message"' "$WORK/login.json")"; exit 1
fi
printf 'Authorization: Bearer %s\n' "$TOKEN" > "$TOKEN_H"; unset TOKEN
echo "login: ok (isAdmin=$(jq -r .isAdmin "$WORK/login.json"))"

# Fixtures: one person, one asset, one album (ids only)
PERSON_ID=$(curl -s -H @"$TOKEN_H" "$BASE/people?size=1" | jq -r '.people[0].id // empty')
ASSET_ID=$(curl -s -H @"$TOKEN_H" -H 'Content-Type: application/json' --data '{"size":1}' "$BASE/search/metadata" | jq -r '.assets.items[0].id // empty')
ALBUM_ID=$(curl -s -H @"$TOKEN_H" "$BASE/albums" | jq -r '.[0].id // empty')
yn() { [ -n "$1" ] && echo yes || echo none; }
echo "fixtures: person=$(yn "$PERSON_ID") asset=$(yn "$ASSET_ID") album=$(yn "$ALBUM_ID")"

# --- 2. Create a scoped key with the session token -----------------------
SCOPES='["person.read","face.read","asset.read","album.read"]'
curl -s -X POST -H @"$TOKEN_H" -H 'Content-Type: application/json' \
  --data "{\"name\":\"family-branch-check (temp)\",\"permissions\":$SCOPES}" \
  -w '\n%{http_code}' "$BASE/api-keys" > "$WORK/key.out"
CODE=$(tail -n1 "$WORK/key.out"); sed '$d' "$WORK/key.out" > "$WORK/key.json"
echo; echo "== Q1: session token creates scoped key -> $CODE"
KEY_ID=$(jq -r '.apiKey.id // .id // empty' "$WORK/key.json" 2>/dev/null || true)
SECRET=$(jq -r '.secret // empty' "$WORK/key.json" 2>/dev/null || true)
if [ -z "$SECRET" ]; then
  echo "  no secret returned: $(jq -r '.message // empty' "$WORK/key.json" 2>/dev/null)"; exit 1
fi
printf 'x-api-key: %s\n' "$SECRET" > "$KEY_H"; unset SECRET
echo "  granted: $(jq -c '.apiKey.permissions // .permissions' "$WORK/key.json")"

probe() {
  echo "$1"
  row "GET /users/me" "$(status "$KEY_H" GET /users/me)"
  row "GET /people" "$(status "$KEY_H" GET '/people?size=1')"
  [ -n "$PERSON_ID" ] && row "GET /people/{id}" "$(status "$KEY_H" GET "/people/$PERSON_ID")"
  [ -n "$PERSON_ID" ] && row "GET /people/{id}/thumbnail" "$(status "$KEY_H" GET "/people/$PERSON_ID/thumbnail")"
  [ -n "$ASSET_ID" ] && row "GET /assets/{id}" "$(status "$KEY_H" GET "/assets/$ASSET_ID")"
  [ -n "$ASSET_ID" ] && row "GET /assets/{id}/thumbnail" "$(status "$KEY_H" GET "/assets/$ASSET_ID/thumbnail")"
  [ -n "$ASSET_ID" ] && row "GET /faces?id={asset}" "$(status "$KEY_H" GET "/faces?id=$ASSET_ID")"
  row "GET /albums" "$(status "$KEY_H" GET /albums)"
  row "POST /search/metadata" "$(status "$KEY_H" POST /search/metadata '{"size":1}')"
  row "GET /api-keys/me" "$(status "$KEY_H" GET /api-keys/me)"
  # Write scopes are checked from the key's granted permission list, not by attempting writes.
  return 0
}

echo; probe "== Q2a: key with $SCOPES"

# Add asset.view and re-test thumbnails
code=$(status "$TOKEN_H" PUT "/api-keys/$KEY_ID" '{"permissions":["person.read","face.read","asset.read","asset.view","album.read"]}')
echo; echo "== Q2b: add asset.view to key -> $code"
probe "   re-test with asset.view"

# --- 3. Plugin / workflow endpoints (session token) ----------------------
echo; echo "== Q3: plugin/workflow endpoints"
for p in /plugins /workflows /plugins/triggers; do
  row "GET $p" "$(status "$TOKEN_H" GET "$p")"
done
echo "  plugins installed: $(curl -s -H @"$TOKEN_H" "$BASE/plugins" | jq -r 'if type=="array" then (map(.name) | join(", ")) else "n/a" end' 2>/dev/null || echo n/a)"
