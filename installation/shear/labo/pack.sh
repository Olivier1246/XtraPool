#!/usr/bin/env bash
# Rebuilds ../install-pool.sh from its two parts: labo/install-pool.head.sh (the script) and
# front/xtrapool-shear-front.mjs (the front's code, carried at the end of the script with
# its SHA-256). To run after any change to either. The front's tests are run first.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(dirname "$HERE")"
NODE="${NODE:-node}"
( cd "$ROOT/front" && "$NODE" --test test.mjs >/dev/null ) || { echo "tests du front en échec : rien n'est écrit" >&2; exit 1; }
bash -n "$HERE/install-pool.head.sh"
SHA="$(sha256sum "$ROOT/front/xtrapool-shear-front.mjs" | cut -d' ' -f1)"
{
    cat "$HERE/install-pool.head.sh"
    printf '#__XTRAPOOL_SHEAR_FRONT__ sha256=%s\n' "$SHA"
    cat "$ROOT/front/xtrapool-shear-front.mjs"
} > "$ROOT/install-pool.sh.new"
chmod 0755 "$ROOT/install-pool.sh.new"
mv -f "$ROOT/install-pool.sh.new" "$ROOT/install-pool.sh"
echo "install-pool.sh écrit ($(wc -l < "$ROOT/install-pool.sh") lignes), front $SHA"
