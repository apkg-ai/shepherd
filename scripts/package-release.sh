#!/usr/bin/env bash
# Builds the release archive for the host platform (plan/13 release artifacts).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
GLIBC_CEILING="2.39"
MACOS_MINIMUM="11.0"

usage() {
  echo "usage: package-release.sh --target TRIPLE --ui-dir DIR --out DIR" >&2
  exit 2
}

fail() {
  echo "package-release: $1" >&2
  exit 1
}

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$@"
  else
    shasum -a 256 "$@"
  fi
}

TARGET=""
UI_DIR=""
OUT=""
while [ "$#" -gt 0 ]; do
  [ "$#" -ge 2 ] || usage
  case "$1" in
    --target) TARGET="$2" ;;
    --ui-dir) UI_DIR="$2" ;;
    --out) OUT="$2" ;;
    *) usage ;;
  esac
  shift 2
done
[ -n "$TARGET" ] && [ -n "$UI_DIR" ] && [ -n "$OUT" ] || usage

case "$TARGET" in
  x86_64-unknown-linux-gnu) ;;
  aarch64-apple-darwin | x86_64-apple-darwin) export MACOSX_DEPLOYMENT_TARGET="$MACOS_MINIMUM" ;;
  *) fail "unsupported target $TARGET" ;;
esac
HOST="$(cd "$ROOT" && rustc -vV | sed -n 's/^host: //p')"
[ "$HOST" = "$TARGET" ] || fail "builds are native only: this host is $HOST, not $TARGET"
[ -f "$UI_DIR/index.html" ] || fail "$UI_DIR/index.html is missing; build the UI first"

COMMIT="$(git -C "$ROOT" rev-parse HEAD)"
if [ -n "$(git -C "$ROOT" status --porcelain)" ]; then
  COMMIT="$COMMIT-dirty"
fi

echo "package-release: building $TARGET at $COMMIT"
(cd "$ROOT/core" && SHEPHERD_SOURCE_COMMIT="$COMMIT" cargo build --release --locked \
  -p shepherd-server -p shepherd-cli -p shepherd-mcp)
BIN="$ROOT/core/target/release"

VERSION="$("$BIN/shepherd-server" --version | awk '{print $2}')"
METADATA="$("$BIN/shepherd-server" version)"
[[ "$METADATA" == *"\"commit\":\"$COMMIT\""* ]] || fail "the built server reports $METADATA, not commit $COMMIT"

NAME="shepherd-$VERSION-$TARGET"
STAGE="$(mktemp -d "${TMPDIR:-/tmp}/shepherd-package.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT
DEST="$STAGE/$NAME"
mkdir -p "$DEST/bin" "$DEST/share/shepherd/ui"
cp "$BIN/shepherd-server" "$BIN/shepherd" "$BIN/shepherd-mcp" "$DEST/bin/"
cp -R "$UI_DIR/." "$DEST/share/shepherd/ui/"
cp "$ROOT/LICENSE" "$DEST/LICENSE"
cp "$ROOT/docs/install.md" "$DEST/INSTALL.md"
printf '%s\n' "$METADATA" >"$DEST/version.json"

for bin in "$DEST"/bin/*; do
  case "$TARGET" in
    *-linux-gnu)
      newest="$(objdump -T "$bin" | grep -o 'GLIBC_[0-9.]*' | sed 's/^GLIBC_//' | sort -uV | tail -n 1)"
      highest="$(printf '%s\n%s\n' "$newest" "$GLIBC_CEILING" | sort -V | tail -n 1)"
      [ "$highest" = "$GLIBC_CEILING" ] || fail "$(basename "$bin") needs glibc $newest, above the $GLIBC_CEILING minimum"
      ;;
    *-apple-darwin)
      # awk reads otool to the end: exiting early could SIGPIPE otool and fail the pipeline.
      minos="$(otool -l "$bin" | awk '$1 == "minos" && !seen { print $2; seen = 1 }')"
      [ "$minos" = "$MACOS_MINIMUM" ] || fail "$(basename "$bin") targets macOS $minos, not $MACOS_MINIMUM"
      ;;
  esac
done

mkdir -p "$OUT"
# COPYFILE_DISABLE keeps macOS tar from adding AppleDouble ._ files.
COPYFILE_DISABLE=1 tar -C "$STAGE" -czf "$OUT/$NAME.tar.gz" "$NAME"
(cd "$OUT" && sha256 "$NAME.tar.gz" >"$NAME.tar.gz.sha256")
echo "package-release: $OUT/$NAME.tar.gz"
