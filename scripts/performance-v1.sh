#!/usr/bin/env bash
# plan/13 performance acceptance (A22) on a release build: the API budget under ten agents,
# the maximum graph in Chromium, a clean SIGTERM, doctor and the workflow invariants.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PORT="${PERF_PORT:-7544}"
BASE="http://127.0.0.1:${PORT}"
OUT="${PERF_OUT:-$ROOT/perf-results}"
BIN="$ROOT/core/target/release"
SERVER_PID=""
DATA_DIR=""
WORK_DIR=""

cleanup() {
  if [ -n "$SERVER_PID" ]; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
  if [ -n "$WORK_DIR" ] && [ -s "$WORK_DIR/daemon.log" ]; then
    cp "$WORK_DIR/daemon.log" "$OUT/daemon.log"
  fi
  for dir in "$DATA_DIR" "$WORK_DIR"; do
    if [ -n "$dir" ]; then
      rm -rf "$dir"
    fi
  done
}
trap cleanup EXIT

for tool in curl cargo node npx; do
  command -v "$tool" >/dev/null 2>&1 || {
    echo "performance: missing required tool: $tool" >&2
    exit 1
  }
done
[ -f "$ROOT/ui/dist/index.html" ] || {
  echo "performance: ui/dist/index.html missing — build the UI first (node --run build in ui/)" >&2
  exit 1
}

mkdir -p "$OUT"
# Absolute, because the graph step runs from ui/.
OUT="$(cd "$OUT" && pwd)"
rm -f "$OUT"/*.json "$OUT/summary.md" "$OUT/daemon.log"
DATA_DIR="$(mktemp -d "${TMPDIR:-/tmp}/shepherd-perf.XXXXXX")"
WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/shepherd-perf.XXXXXX")"

echo "performance: building the release server..."
(cd "$ROOT/core" && cargo build --release -q -p shepherd-server)

"$BIN/shepherd-server" --data-dir "$DATA_DIR" serve --port "$PORT" --ui-dir "$ROOT/ui/dist" \
  >"$WORK_DIR/daemon.log" 2>&1 &
SERVER_PID=$!

booted=false
for _ in $(seq 1 50); do
  if curl -fsS "$BASE/health" >/dev/null 2>&1; then
    booted=true
    break
  fi
  kill -0 "$SERVER_PID" 2>/dev/null || { echo "performance: FAIL — server exited during boot" >&2; exit 1; }
  sleep 0.1
done
[ "$booted" = true ] || { echo "performance: FAIL — server did not answer /health within 5s" >&2; exit 1; }

# Every step runs, so one failure still leaves the others' measurements in the report.
api=0
node "$ROOT/tests/performance-v1.ts" load --url "$BASE" \
  --owner-token-file "$DATA_DIR/owner-token" --out "$OUT/api.json" || api=$?

graph=0
(
  cd "$ROOT/ui"
  PLAYWRIGHT_BASE_URL="$BASE" SHEPHERD_OWNER_TOKEN="$(cat "$DATA_DIR/owner-token")" \
    SHEPHERD_PERF=1 SHEPHERD_PERF_OUT="$OUT/graph.json" \
    npx playwright test e2e/graph-scale.spec.ts -g "maximum graph"
) || graph=$?

shutdown=0
# A daemon that exited before SIGTERM fails this step whatever its status.
kill -TERM "$SERVER_PID" 2>/dev/null || shutdown=1
wait "$SERVER_PID" || shutdown=$?
SERVER_PID=""

doctor=0
"$BIN/shepherd-server" --data-dir "$DATA_DIR" doctor --json >"$OUT/doctor.json" || doctor=$?

invariants=0
node "$ROOT/tests/performance-v1.ts" check --db "$DATA_DIR/shepherd.db" \
  --out "$OUT/invariants.json" || invariants=$?

passed=0
node "$ROOT/tests/performance-v1.ts" report --dir "$OUT" \
  --exit-codes "api=$api,graph=$graph,shutdown=$shutdown,doctor=$doctor,invariants=$invariants" ||
  passed=$?
cat "$OUT/summary.md"
# The last status is the script's; an explicit exit here hides the trap from ShellCheck.
[ "$passed" -eq 0 ]
