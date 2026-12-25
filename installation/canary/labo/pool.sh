#!/bin/bash
# Starts the pool of the lab. Extra options are passed on.
cd /tmp/cpool-lab || exit 1
printf 'canary:rpcA\n%s\n' "${WALLET_PW-labo-pool-0001}" | nohup ./xtrapool-canary --pool-address "$(cat pool.txt)" --state state.json \
  --rpc 127.0.0.1:28421 --listen-pplns 127.0.0.1:23344 --listen-solo 127.0.0.1:23345 --stats 127.0.0.1:23346 \
  --confirmations 3 --share-time 5 --payout-interval 15 --pplns-window 30000 --fee 1 "$@" >> pool.log 2>&1 &
echo $! > pool.pid
