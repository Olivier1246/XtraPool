#!/usr/bin/env bash
# Puts a fresh copy of the folder "pool" at the end of install-pool.sh, so that the script
# is the only file to copy to the machine of the node. To be run after any change in
# pool/ (Cargo.toml, Cargo.lock, rust-toolchain.toml, src/*.rs).
#
# Usage:   labo/pack.sh          (from anywhere; works on ../install-pool.sh and ../pool)
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SCRIPT="$ROOT/install-pool.sh"
MARK='#__XTRAPOOL_CANARY_POOL_SOURCE__'
FILES=(Cargo.lock Cargo.toml rust-toolchain.toml src/ledger.rs src/main.rs src/rpc.rs src/stratum.rs src/work.rs)

for file in "${FILES[@]}"; do
    [ -f "$ROOT/pool/$file" ] || { echo "ERREUR : fichier absent : pool/$file" >&2; exit 1; }
done
TMP="$(mktemp -d)"; trap 'rm -rf "$TMP"' EXIT
# Same bytes for the same sources: fixed order, dates and owners.
tar -C "$ROOT/pool" --sort=name --mtime='2026-01-01 00:00:00Z' --owner=0 --group=0 \
    --numeric-owner --mode=0644 -cf - "${FILES[@]}" | gzip -n -9 > "$TMP/pool.tar.gz"
# The script without its former copy of the source.
sed "/^$MARK\$/,\$d" "$SCRIPT" > "$TMP/script"
tail -n 1 "$TMP/script" | grep -qx 'exit 0' || { echo "ERREUR : $SCRIPT ne finit pas par « exit 0 »" >&2; exit 1; }
{
    cat "$TMP/script"
    printf '%s\n' "$MARK"
    printf '#sha256 %s\n' "$(sha256sum "$TMP/pool.tar.gz" | cut -c1-64)"
    base64 -w 100 "$TMP/pool.tar.gz" | sed 's/^/#/'
} > "$TMP/new"
cat "$TMP/new" > "$SCRIPT"
echo "install-pool.sh : code de la pool mis à jour ($(stat -c %s "$TMP/pool.tar.gz") octets compressés, $(wc -c < "$SCRIPT") octets en tout)"
