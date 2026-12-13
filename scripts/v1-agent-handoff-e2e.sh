#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PORT="${HANDOFF_PORT:-7543}"
BASE="http://127.0.0.1:${PORT}"
BIN="$ROOT/core/target/debug"
SERVER_PID=""
DATA_DIR=""
WORK_DIR=""

cleanup() {
  local status=$?
  if [ "$status" -ne 0 ] && [ -n "$WORK_DIR" ] && [ -s "$WORK_DIR/daemon.log" ]; then
    echo "agent-handoff: daemon log tail:" >&2
    tail -n 40 "$WORK_DIR/daemon.log" >&2
  fi
  if [ -n "$SERVER_PID" ]; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
  for dir in "$DATA_DIR" "$WORK_DIR"; do
    if [ -n "$dir" ]; then
      rm -rf "$dir"
    fi
  done
}
trap cleanup EXIT

for tool in hurl curl cargo node; do
  command -v "$tool" >/dev/null 2>&1 || {
    echo "agent-handoff: missing required tool: $tool" >&2
    exit 1
  }
done

DATA_DIR="$(mktemp -d "${TMPDIR:-/tmp}/shepherd-handoff.XXXXXX")"
WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/shepherd-handoff.XXXXXX")"
# API-only suite: a stub index satisfies the daemon's UI check without a UI build.
mkdir "$WORK_DIR/ui"
echo '<!doctype html><div id="root"></div>' >"$WORK_DIR/ui/index.html"

echo "agent-handoff: building server, CLI and MCP adapter..."
(cd "$ROOT/core" && cargo build -q -p shepherd-server -p shepherd-cli -p shepherd-mcp)

"$BIN/shepherd-server" --data-dir "$DATA_DIR" serve --port "$PORT" --ui-dir "$WORK_DIR/ui" \
  >"$WORK_DIR/daemon.log" 2>&1 &
SERVER_PID=$!

booted=false
for _ in $(seq 1 50); do
  if curl -fsS "$BASE/health" >/dev/null 2>&1; then
    booted=true
    break
  fi
  kill -0 "$SERVER_PID" 2>/dev/null || { echo "agent-handoff: FAIL — server exited during boot" >&2; exit 1; }
  sleep 0.1
done
[ "$booted" = true ] || { echo "agent-handoff: FAIL — server did not answer /health within 5s" >&2; exit 1; }

OWNER_TOKEN_FILE="$DATA_DIR/owner-token"
for label in planner reviewer executor; do
  echo "{\"label\": \"$label\"}" | "$BIN/shepherd" --url "$BASE" --token-file "$OWNER_TOKEN_FILE" \
    api createAgent --body-file - --output "$WORK_DIR/$label.token" >/dev/null
done

# Tokens go through a private file, not argv, so they never show in the process list.
VARS="$WORK_DIR/hurl.vars"
(
  umask 077
  {
    echo "base_url=$BASE"
    echo "origin=$BASE"
    echo "owner_token=$(cat "$OWNER_TOKEN_FILE")"
    for label in planner reviewer executor; do
      echo "${label}_token=$(cat "$WORK_DIR/$label.token")"
    done
  } >"$VARS"
)

echo "agent-handoff: REST rules (hurl)"
hurl --variables-file "$VARS" --test "$ROOT/tests/hurl/10-v1-agent-handoff.hurl"

echo "agent-handoff: guide workflow (CLI and MCP)"
node "$ROOT/tests/v1-agent-workflow.ts" \
  --url "$BASE" \
  --owner-token-file "$OWNER_TOKEN_FILE" \
  --planner-token-file "$WORK_DIR/planner.token" \
  --reviewer-token-file "$WORK_DIR/reviewer.token" \
  --executor-token-file "$WORK_DIR/executor.token" \
  --cli "$BIN/shepherd" \
  --mcp "$BIN/shepherd-mcp"

echo "agent-handoff: PASS"
