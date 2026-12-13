#!/usr/bin/env bash
# Installs a release archive as docs/install.md describes and drives it end to end (plan/13).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
[ "$#" -eq 1 ] || {
  echo "usage: release-smoke.sh ARCHIVE" >&2
  exit 2
}
ARCHIVE="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
NAME="$(basename "$ARCHIVE" .tar.gz)"
PORT="${RELEASE_SMOKE_PORT:-7544}"
BASE="http://127.0.0.1:$PORT"
WORK=""
SERVER_PID=""

fail() {
  echo "release-smoke: FAIL — $1" >&2
  exit 1
}

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$@"
  else
    shasum -a 256 "$@"
  fi
}

cleanup() {
  local status=$?
  if [ -n "$SERVER_PID" ]; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
  if [ "$status" -ne 0 ] && [ -s "$WORK/daemon.log" ]; then
    echo "release-smoke: daemon log tail:" >&2
    tail -n 40 "$WORK/daemon.log" >&2
  fi
  [ -z "$WORK" ] || rm -rf "$WORK"
}
trap cleanup EXIT

for tool in curl node tar; do
  command -v "$tool" >/dev/null 2>&1 || fail "missing required tool: $tool"
done
WORK="$(mktemp -d "${TMPDIR:-/tmp}/shepherd-release.XXXXXX")"
mkdir "$WORK/cwd" "$WORK/install" "$WORK/tampered"
mkdir -m 700 "$WORK/data"
DATA="$WORK/data"
INSTALL="$WORK/install/$NAME"

echo "release-smoke: checksums_verify"
(cd "$(dirname "$ARCHIVE")" && sha256 -c "$NAME.tar.gz.sha256") >/dev/null || fail "$NAME.tar.gz does not match its checksum"
cp "$ARCHIVE" "$ARCHIVE.sha256" "$WORK/tampered/"
printf '\0' >>"$WORK/tampered/$NAME.tar.gz"
if (cd "$WORK/tampered" && sha256 -c "$NAME.tar.gz.sha256") >/dev/null 2>&1; then
  fail "a tampered archive passed its checksum"
fi

echo "release-smoke: archive_layout"
tar -xzf "$ARCHIVE" -C "$WORK/install"
for path in bin/shepherd-server bin/shepherd bin/shepherd-mcp share/shepherd/ui/index.html LICENSE INSTALL.md version.json; do
  [ -e "$INSTALL/$path" ] || fail "the archive lacks $path"
done
[ "$(cat "$INSTALL/version.json")" = "$("$INSTALL/bin/shepherd-server" version)" ] || fail "version.json does not match the packaged server"
VERSION="$("$INSTALL/bin/shepherd-server" --version | awk '{print $2}')"
[[ "$NAME" == "shepherd-$VERSION-"* ]] || fail "$NAME is not named for version $VERSION"
grep -q 'not signed or notarized' "$INSTALL/INSTALL.md" || fail "INSTALL.md must say the archives are not signed or notarized"

start() {
  # From an unrelated directory with no override: the UI must come from the install itself.
  (cd "$WORK/cwd" && exec env -u SHEPHERD_UI_DIR "$INSTALL/bin/shepherd-server" --data-dir "$DATA" serve --port "$PORT") \
    >>"$WORK/daemon.log" 2>&1 &
  SERVER_PID=$!
  for _ in $(seq 1 100); do
    if health="$(curl -fsS "$BASE/health" 2>/dev/null)" && [[ "$health" == *'"status":"pass"'* ]]; then
      return 0
    fi
    kill -0 "$SERVER_PID" 2>/dev/null || fail "the daemon exited during boot"
    sleep 0.1
  done
  fail "the daemon did not report healthy within 10s"
}

stop() {
  kill -TERM "$SERVER_PID"
  local status=0
  wait "$SERVER_PID" || status=$?
  SERVER_PID=""
  [ "$status" -eq 0 ] || fail "SIGTERM stopped the daemon with status $status"
}

echo "release-smoke: launch_from_unrelated_cwd"
start
node "$ROOT/tests/release-smoke.ts" --url "$BASE" --owner-token-file "$DATA/owner-token" \
  --bin-dir "$INSTALL/bin" --record "$WORK/project-id"
stop

echo "release-smoke: backup_restore_restart"
"$INSTALL/bin/shepherd-server" --data-dir "$DATA" backup --output "$WORK/backup" >/dev/null
"$INSTALL/bin/shepherd-server" --data-dir "$DATA" restore --from "$WORK/backup" >/dev/null
start
PROJECT="$(cat "$WORK/project-id")"
"$INSTALL/bin/shepherd" --url "$BASE" --token-file "$DATA/owner-token" --json \
  api getProject --project-id "$PROJECT" >/dev/null || fail "the restored daemon lost project $PROJECT"
stop

echo "release-smoke: missing_ui_assets_fail"
cp -R "$INSTALL" "$WORK/broken"
rm -rf "$WORK/broken/share/shepherd/ui"
(cd "$WORK/cwd" && exec env -u SHEPHERD_UI_DIR "$WORK/broken/bin/shepherd-server" --data-dir "$WORK/broken-data" serve --port "$PORT") \
  >"$WORK/broken.log" 2>&1 &
broken=$!
for _ in $(seq 1 50); do
  kill -0 "$broken" 2>/dev/null || break
  sleep 0.1
done
if kill -0 "$broken" 2>/dev/null; then
  kill "$broken"
  fail "the daemon started without its UI"
fi
if wait "$broken"; then
  fail "the daemon exited 0 without its UI"
fi
grep -q 'share/shepherd/ui/index.html is missing' "$WORK/broken.log" || fail "the refusal does not name the missing UI: $(cat "$WORK/broken.log")"
grep -q -- '--ui-dir' "$WORK/broken.log" || fail "the refusal does not name --ui-dir"
[ ! -e "$WORK/broken-data" ] || fail "a broken install created its data directory"

echo "release-smoke: PASS $NAME"
