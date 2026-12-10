#!/usr/bin/env bash
# End-to-end check of "Connect to Immich" against the running dev machine containers:
# Family Branch (localhost:8099) + test Immich (localhost:2283). Never production.
# Uses the test login in dev/test-account.env. Prints statuses only, never secrets.
# Ends by disconnecting, so it leaves no "Family Branch" key behind in Immich.
set -euo pipefail
cd "$(dirname "$0")"

FB="${FB_URL:-http://localhost:8099}"
IM="${IMMICH_TEST_URL:-http://localhost:2283}/api"
for u in "$FB" "$IM"; do
  case "$u" in http://localhost:*|http://127.0.0.1:*) ;; *) echo "Refusing non-localhost URL: $u"; exit 1 ;; esac
done
set -a; . ./test-account.env; set +a
[ -n "${IMMICH_TEST_EMAIL:-}" ] && [ -n "${IMMICH_TEST_PASSWORD:-}" ] || { echo "Fill dev/test-account.env"; exit 1; }

WORK="$(mktemp -d "$PWD/.check-tmp.XXXXXX")"; chmod 700 "$WORK"
trap 'rm -rf "$WORK"' EXIT
JAR="$WORK/jar"
FAILS=0
check() { # check <label> <actual> <expected>
  if [ "$2" = "$3" ]; then printf '  ok    %-50s %s\n' "$1" "$2"
  else printf '  FAIL  %-50s got %s, want %s\n' "$1" "$2" "$3"; FAILS=$((FAILS+1)); fi
}
# Form bodies go through files so the password never appears in a process list.
jq -rn '"email=\(env.IMMICH_TEST_EMAIL|@uri)&password=\(env.IMMICH_TEST_PASSWORD|@uri)"' > "$WORK/login.form"
jq -rn '"password=\(env.IMMICH_TEST_PASSWORD|@uri)"' > "$WORK/pw.form"

fb() { curl -s -o "$WORK/body" -w '%{http_code} %{redirect_url}' -b "$JAR" -c "$JAR" "$@"; }
fb_login() { fb -X POST -H 'Content-Type: application/x-www-form-urlencoded' --data @"$WORK/login.form" "$FB/login"; }

# How many keys named "Family Branch" the test user has in Immich (admin view via a session).
fb_keys_in_immich() {
  local tok n
  tok=$(jq -n '{email: env.IMMICH_TEST_EMAIL, password: env.IMMICH_TEST_PASSWORD}' \
    | curl -s -H 'Content-Type: application/json' --data @- "$IM/auth/login" | jq -r '.accessToken // empty')
  [ -n "$tok" ] || { echo "?"; return; }
  printf 'Authorization: Bearer %s\n' "$tok" > "$WORK/tok.h"
  n=$(curl -s -H @"$WORK/tok.h" "$IM/api-keys" | jq '[.[] | select(.name == "Family Branch")] | length')
  curl -s -o /dev/null -X POST -H @"$WORK/tok.h" "$IM/auth/logout"
  rm -f "$WORK/tok.h"; echo "$n"
}

echo "== Family Branch $FB, test Immich $IM"
check "health" "$(curl -s -o /dev/null -w '%{http_code}' "$FB/health")" 200
before=$(fb_keys_in_immich)
echo "  ('Family Branch' keys in Immich before: $before)"

echo "-- signed out"
check "GET / redirects to login" "$(fb "$FB/")" "303 $FB/login"
check "GET /login" "$(fb "$FB/login" | cut -d' ' -f1)" 200
check "wrong password refused" "$(fb -X POST -H 'Content-Type: application/x-www-form-urlencoded' --data 'email=nobody%40example.com&password=wrong' "$FB/login" | cut -d' ' -f1)" 401

echo "-- sign in"
check "POST /login" "$(fb_login)" "303 $FB/"
check "GET / shows connected" "$(fb "$FB/" | cut -d' ' -f1)/$(grep -c 'Connected to Immich' "$WORK/body")" "200/1"
check "/immich/ping with user's key" "$(fb "$FB/immich/ping" | cut -d' ' -f1)/$(jq .status "$WORK/body")" "200/200"
check "one 'Family Branch' key in Immich" "$(fb_keys_in_immich)" 1

echo "-- sign out, sign in again"
check "POST /logout" "$(fb -X POST "$FB/logout")" "303 $FB/login"
check "session gone" "$(fb "$FB/")" "303 $FB/login"
check "POST /login again" "$(fb_login)" "303 $FB/"
check "key reused (still one)" "$(fb_keys_in_immich)" 1

echo "-- disconnect"
check "POST /disconnect" "$(fb -X POST -H 'Content-Type: application/x-www-form-urlencoded' --data @"$WORK/pw.form" "$FB/disconnect")" "303 $FB/login"
check "session gone" "$(fb "$FB/")" "303 $FB/login"
check "key revoked in Immich" "$(fb_keys_in_immich)" 0

echo; [ "$FAILS" -eq 0 ] && echo "All checks passed." || { echo "$FAILS check(s) failed."; exit 1; }
