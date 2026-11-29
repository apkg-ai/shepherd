#!/usr/bin/env bash
# Regenerates src/generated (gitignored) from openapi/shepherd.yaml — run
# before cargo build/test. Formats generated files only, so hand-written drift
# still fails CI's cargo fmt --check.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"

command -v openapi-to-rust >/dev/null 2>&1 || {
  echo "regen: openapi-to-rust not found. Install the pinned version:" >&2
  echo "regen:   cargo install openapi-to-rust --version 0.17.0 --locked" >&2
  exit 1
}

(cd "$ROOT/core/shepherd-server" && openapi-to-rust generate)
(cd "$ROOT/core/shepherd-client" && openapi-to-rust generate)
find "$ROOT"/core/*/src/generated -name '*.rs' -exec rustfmt --edition 2024 {} +

echo "regen: Rust wire types regenerated (server + client)"
