#!/usr/bin/env bash
# Builds installation/imoney/install-pool.sh from labo/install-pool.head.sh and the front:
# one file to copy to the pool's machine. To be run after any change to either.
set -euo pipefail
cd "$(dirname "$0")/.."
python3 - <<'PY'
head = open("labo/install-pool.head.sh").read()
front = open("front/xtrapool-imoney-front.py").read().rstrip("\n")
assert head.count("@@FRONT@@") == 1 and "FRONT_EOF" not in front
open("install-pool.sh", "w").write(head.replace("@@FRONT@@", front))
PY
chmod +x install-pool.sh
bash -n install-pool.sh
echo "install-pool.sh: $(wc -l < install-pool.sh) lines"
