#!/bin/bash
# Laboratoire Zecnero (Regtest) : zecnerod sans cookie sur 0.0.0.0:18732, puis
# `zecnero-wallet serve` sur l'adresse locale, port 18735, avec jeton.
# Règles du réseau principal : NU2 dès le bloc 1 (rx/zecnero2, Orchard seul),
# récompenses à protéger avant dépense.
# Les programmes (zecnerod 1.0.0, zecnero-wallet 0.4.2) viennent de
# downloads.zecnero.org, sommes SHA-256 vérifiées ; ils sont dans $ROOT/bin.
set -euo pipefail
ROOT=${ZMR_LAB:-/home/claude/zmr}
REG=$ROOT/reg
IP=${ZMR_LAB_IP:-$(hostname -I | awk '{print $1}')}
export ZWALLET_PASSPHRASE=${ZWALLET_PASSPHRASE:-lab-passphrase-zmr}
cd "$REG"
if ! pgrep -f "zecnerod -c zecnerod.toml" >/dev/null; then
  nohup "$ROOT/bin/zecnerod" -c zecnerod.toml start > node.log 2>&1 &
fi
for _ in $(seq 60); do
  curl -s -m 3 -H 'content-type: application/json' \
    -d '{"jsonrpc":"2.0","id":1,"method":"getblockcount","params":[]}' \
    http://127.0.0.1:18732/ | grep -q result && break
  sleep 1
done
if ! pgrep -f "zecnero-wallet .*pool.wallet serve" >/dev/null; then
  nohup "$ROOT/bin/zecnero-wallet" --network regtest --wallet w/pool.wallet serve \
    --listen "$IP:18735" --allow-non-loopback --sync-interval 3 > serve.log 2>&1 &
fi
sleep 4
echo "noeud   : http://$IP:18732 (sans identifiant)"
echo "service : http://$IP:18735 (jeton : $REG/w/pool.wallet.rpc-token)"
