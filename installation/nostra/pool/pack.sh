#!/usr/bin/env bash
# Puts the pool's source (this folder) at the end of ../linux/install-pool.sh, so that the
# install script is the only file to copy to the machine. To run after any change here.
#
#   ./pack.sh
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TARGET="$HERE/../linux/install-pool.sh"
MARK='#__XTRAPOOL_NOSTRA_POOL_SOURCE__'
FILES=(pool.mjs ledger.mjs ledger.test.mjs register.mjs)

[ -f "$TARGET" ] || { echo "pack.sh: $TARGET absent" >&2; exit 1; }
cd "$HERE"
for f in "${FILES[@]}"; do [ -f "$f" ] || { echo "pack.sh: $f absent" >&2; exit 1; }; done
node --check pool.mjs
node --test ledger.test.mjs >/dev/null || { echo "pack.sh: the register's tests fail, nothing packed" >&2; exit 1; }

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
# Same bytes for the same source: fixed dates, owners and order.
tar --sort=name --mtime='2026-01-01 00:00:00Z' --owner=0 --group=0 --numeric-owner -cf - "${FILES[@]}" | gzip -n -9 > "$WORK/pool.tar.gz"
SUM="$(sha256sum "$WORK/pool.tar.gz" | cut -c1-64)"
# The script itself, up to the line before the mark.
if grep -qx "$MARK" "$TARGET"; then sed "/^$MARK\$/,\$d" "$TARGET" > "$WORK/head"; else cat "$TARGET" > "$WORK/head"; fi
{
    cat "$WORK/head"
    printf '%s\n' "$MARK"
    printf '#sha256 %s\n' "$SUM"
    base64 -w 76 "$WORK/pool.tar.gz" | sed 's/^/#/'
} > "$WORK/out"
bash -n "$WORK/out"
cat "$WORK/out" > "$TARGET"
echo "install-pool.sh: pool source packed ($(wc -c < "$WORK/pool.tar.gz") bytes, sha256 $SUM)"
