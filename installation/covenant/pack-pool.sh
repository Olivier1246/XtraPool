#!/usr/bin/env bash
# pack-pool.sh - writes the source of the pool (pool/: Cargo.toml, Cargo.lock,
# rust-toolchain.toml, src/*.rs) at the end of linux/install-pool.sh, so that the script
# alone is enough on the pool's machine. To run after any change under pool/, before the
# commit. The same files give the same archive (fixed dates, sorted names).
#
#   bash installation/covenant/pack-pool.sh           rewrites the end of install-pool.sh
#   bash installation/covenant/pack-pool.sh --check   says whether it is up to date (exit 1 if not)
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SCRIPT="$HERE/linux/install-pool.sh"
MARK='#__XTRAPOOL_COVENANT_POOL_SOURCE__'
FILES="Cargo.lock Cargo.toml rust-toolchain.toml src/engine.rs src/ledger.rs src/main.rs src/node.rs src/pay.rs src/stratum.rs"
cd "$HERE/pool"
[ "$(find src -maxdepth 1 -name '*.rs' | LC_ALL=C sort | tr '\n' ' ')" = "$(printf '%s\n' $FILES | grep '^src/' | tr '\n' ' ')" ] \
    || { echo "pack-pool.sh: pool/src does not hold exactly the files listed here and in install-pool.sh (POOL_FILES)" >&2; exit 1; }
grep -q "^POOL_FILES=\"$FILES\"\$" "$SCRIPT" || { echo "pack-pool.sh: POOL_FILES of install-pool.sh differs from the list here" >&2; exit 1; }
TMP="$(mktemp -d)"; trap 'rm -rf "$TMP"' EXIT
# shellcheck disable=SC2086
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime='2026-01-01 00:00:00Z' --mode='u=rw,go=r' -cf - $FILES | gzip -n -9 > "$TMP/pool.tar.gz"
{
    sed "/^$MARK\$/,\$d" "$SCRIPT"
    printf '%s\n#sha256 %s\n' "$MARK" "$(sha256sum "$TMP/pool.tar.gz" | cut -c1-64)"
    base64 -w 100 "$TMP/pool.tar.gz" | sed 's/^/#/'
} > "$TMP/install-pool.sh"
if [ "${1:-}" = "--check" ]; then
    cmp -s "$TMP/install-pool.sh" "$SCRIPT" && { echo "install-pool.sh carries the pool's current source"; exit 0; }
    echo "install-pool.sh does NOT carry the pool's current source: run pack-pool.sh" >&2; exit 1
fi
cat "$TMP/install-pool.sh" > "$SCRIPT"
echo "install-pool.sh: $(wc -c < "$SCRIPT") bytes, pool source $(sha256sum "$TMP/pool.tar.gz" | cut -c1-16)…"
