#!/bin/bash
# Lab only: two zcashd nodes on a private chain (regtest). Node 1 (RPC 18232) is the pool's
# node and wallet; node 2 (RPC 18234) is only its peer: Miningcore waits for a peer before
# it opens the mining ports. The private chain of Zcash uses Equihash 48,5, which Miningcore
# cannot verify: no share and no block can be tried here.
Z=/home/claude/pool/zec
for d in data data2; do
  pgrep -f "zcashd -datadir=$Z/$d\$" >/dev/null || ( setsid nohup $Z/bin/zcashd -datadir=$Z/$d > $Z/$d.log 2>&1 < /dev/null & )
  [ $d = data ] && sleep 10
done
for _ in $(seq 1 40); do
  n=$($Z/bin/zcash-cli -datadir=$Z/data getconnectioncount 2>/dev/null); [ "${n:-0}" -ge 1 ] && break; sleep 1
done
echo "zcash: hauteur $($Z/bin/zcash-cli -datadir=$Z/data getblockcount 2>/dev/null), pairs ${n:-0}"
