#!/usr/bin/env bash
# Lab only: a private Lataris chain (regtest) with the reference pool ltr-pool and one miner,
# to try the website against a real /stats.
#
# Needs the official 0.1.1 programs, downloaded and verified as in Installer_pool_Lataris.md
# (two signatures, one checksum), and three regtest addresses:
#   LTR_BIN        directory holding latarisd, ltr-pool and ltr-miner
#   LTR_LAB        working directory (default: /home/claude/ltr)
#   LTR_POOL_ADDR  the pool's address          (rlt1p…)
#   LTR_MINER_ADDR the miner's payout address  (rlt1p…)
#
# Ports: node RPC 47532 (regtest default), miners 3341, /stats on 127.0.0.1:47351 — the two
# of the real server, so that the nginx route is tried as it is installed.
#
#   ltr_lab_up.sh          start node, pool and miner
#   ltr_lab_up.sh stop     stop what this script started
set -u
BIN=${LTR_BIN:?LTR_BIN is not set}
LAB=${LTR_LAB:-/home/claude/ltr}
mkdir -p "$LAB/node" "$LAB/run"

if [ "${1:-}" = stop ]; then
    for name in miner pool node; do
        [ -s "$LAB/run/$name.pid" ] && kill "$(cat "$LAB/run/$name.pid")" 2>/dev/null
        rm -f "$LAB/run/$name.pid"
    done
    exit 0
fi

POOL_ADDR=${LTR_POOL_ADDR:?LTR_POOL_ADDR is not set}
MINER_ADDR=${LTR_MINER_ADDR:?LTR_MINER_ADDR is not set}

nohup "$BIN/latarisd" --network regtest --datadir "$LAB/node" >"$LAB/run/node.log" 2>&1 &
echo $! >"$LAB/run/node.pid"
"$BIN/lataris-cli" --network regtest --datadir "$LAB/node" --rpcwait 30 getblockcount >/dev/null || {
    echo "node did not answer: see $LAB/run/node.log" >&2; exit 1; }

nohup "$BIN/ltr-pool" --network regtest --address "$POOL_ADDR" --ledger "$LAB/ledger.jsonl" \
    --fee-bps 100 --listen 127.0.0.1:3341 --metrics 127.0.0.1:47351 --datadir "$LAB/node" \
    --tag /XtraPool/ >"$LAB/run/pool.log" 2>&1 &
echo $! >"$LAB/run/pool.pid"
for _ in $(seq 1 30); do
    curl -fs -m 2 http://127.0.0.1:47351/stats >/dev/null && break
    sleep 1
done

nohup "$BIN/ltr-miner" --network regtest --pool 127.0.0.1:3341 --user "$MINER_ADDR" \
    --worker lab --threads 1 --mode light >"$LAB/run/miner.log" 2>&1 &
echo $! >"$LAB/run/miner.pid"
echo "node, pool and miner started; logs in $LAB/run"
