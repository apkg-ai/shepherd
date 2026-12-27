#!/usr/bin/env bash
# Starts a seeded daemon for UI work; --screenshots DIR also runs the screenshot script, then stops.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PORT="${DEMO_PORT:-7437}"
BASE="http://127.0.0.1:${PORT}"
SCREENSHOTS_DIR=""
SERVER_PID=""
DATA_DIR=""
LOG=""
KEEP_DATA=0

usage() {
  echo "usage: scripts/demo.sh [--screenshots DIR]" >&2
}

while [ $# -gt 0 ]; do
  case "$1" in
    --screenshots)
      [ $# -ge 2 ] || { usage; exit 2; }
      SCREENSHOTS_DIR="$2"
      shift 2
      ;;
    *)
      usage
      exit 2
      ;;
  esac
done

for tool in curl cargo node; do
  command -v "$tool" >/dev/null 2>&1 || {
    echo "demo: missing required tool: $tool" >&2
    exit 1
  }
done

[ -f "$ROOT/ui/dist/index.html" ] || {
  echo "demo: ui/dist/index.html missing — build the UI first: node --run build in ui/" >&2
  exit 1
}

if curl -fsS "$BASE/health" >/dev/null 2>&1; then
  echo "demo: port $PORT is in use. Stop that daemon to use node --run dev (its proxy is fixed at 127.0.0.1:7437), or set DEMO_PORT for --screenshots and direct API use." >&2
  exit 1
fi

if [ -n "${DEMO_DATA_DIR:-}" ]; then
  DATA_DIR="$DEMO_DATA_DIR"
  KEEP_DATA=1
else
  DATA_DIR="$(mktemp -d "${TMPDIR:-/tmp}/shepherd-demo.XXXXXX")"
fi

cleanup() {
  if [ -n "$SERVER_PID" ]; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
  if [ -n "$LOG" ]; then
    rm -f "$LOG"
  fi
  if [ "$KEEP_DATA" -eq 0 ] && [ -n "$DATA_DIR" ]; then
    rm -rf "$DATA_DIR"
  fi
}
log_tail() {
  echo "demo: last daemon log lines:" >&2
  tail -n 40 "$LOG" >&2
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

LOG="$(mktemp "${TMPDIR:-/tmp}/shepherd-demo-log.XXXXXX")"

echo "demo: building server..."
(cd "$ROOT/core" && cargo build -q -p shepherd-server)

# --dev admits the Vite dev origin, so sign-in through node --run dev works.
"$ROOT/core/target/debug/shepherd-server" \
  --data-dir "$DATA_DIR" \
  serve \
  --port "$PORT" \
  --ui-dir "$ROOT/ui/dist" \
  --dev \
  >"$LOG" 2>&1 &
SERVER_PID=$!

booted=false
for _ in $(seq 1 50); do
  if curl -fsS "$BASE/health" >/dev/null 2>&1; then
    booted=true
    break
  fi
  kill -0 "$SERVER_PID" 2>/dev/null || { echo "demo: FAIL — server exited during boot" >&2; log_tail; exit 1; }
  sleep 0.1
done
[ "$booted" = true ] || { echo "demo: FAIL — server did not answer /health within 5s" >&2; log_tail; exit 1; }

OWNER_TOKEN="$(cat "$DATA_DIR/owner-token")"

# The seed archives "Legacy billing" last, so only a complete workspace lists it as archived.
active="$(curl -fsS -H "Authorization: Bearer $OWNER_TOKEN" "$BASE/api/v1/projects")"
all="$(curl -fsS -H "Authorization: Bearer $OWNER_TOKEN" "$BASE/api/v1/projects?include_archived=true")"
if [[ "$all" == *'"Legacy billing"'* && "$active" != *'"Legacy billing"'* ]]; then
  echo "demo: workspace in $DATA_DIR already seeded, skipping seed"
elif [[ "$all" == *'"Payments platform"'* ]]; then
  echo "demo: the workspace in $DATA_DIR is incomplete (an earlier seed failed); remove it or set DEMO_DATA_DIR to a new directory" >&2
  exit 1
else
  if ! BASE="$BASE" OWNER_TOKEN="$OWNER_TOKEN" node "$ROOT/scripts/demo/seed.ts"; then
    log_tail
    exit 1
  fi
fi

if [ -z "$SCREENSHOTS_DIR" ]; then
  echo "demo: UI at $BASE"
  echo "demo: owner token: $OWNER_TOKEN"
  echo "demo: data directory: $DATA_DIR"
  echo "demo: daemon log: $LOG"
  echo "demo: stop with Ctrl-C"
  wait "$SERVER_PID"
else
  mkdir -p "$SCREENSHOTS_DIR"
  # Absolute, because the screenshot script runs from ui/.
  SCREENSHOTS_DIR="$(cd "$SCREENSHOTS_DIR" && pwd)"
  status=0
  (cd "$ROOT/ui" && BASE="$BASE" OWNER_TOKEN="$OWNER_TOKEN" OUT="$SCREENSHOTS_DIR" node scripts/screenshots.ts) || status=$?
  if [ "$status" -ne 0 ]; then
    log_tail
  fi
  exit "$status"
fi
