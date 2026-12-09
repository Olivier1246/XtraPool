#!/bin/bash
# Lab only: private Ravencoin chain (regtest) with KawPow.
# Ravencoin's regtest only switches to KawPow at a date in 2083 (chainparams.cpp,
# nKAAAWWWPOWActivationTime = 3582830167), so both nodes run with a shifted clock (faketime).
# The pool's node has one peer: without a peer it refuses getblocktemplate ("Raven is not connected!").
cd /home/claude/pool
pgrep -f "ravend -datadir=$PWD/rvndata " >/dev/null || nohup faketime -f '+58y' rvn/bin/ravend -datadir=$PWD/rvndata -daemon=0 >logs/ravend.log 2>&1 &
sleep 3
pgrep -f "ravend -datadir=$PWD/rvndata2 " >/dev/null || nohup faketime -f '+58y' rvn/bin/ravend -datadir=$PWD/rvndata2 -daemon=0 >logs/ravend2.log 2>&1 &
for _ in $(seq 1 40); do
  n=$(rvn/bin/raven-cli -datadir=$PWD/rvndata -rpcport=18966 getconnectioncount 2>/dev/null)
  [ "${n:-0}" -ge 1 ] && { echo "ravencoin regtest: hauteur $(rvn/bin/raven-cli -datadir=$PWD/rvndata -rpcport=18966 getblockcount), $n pair"; exit 0; }
  sleep 1
done
echo "ravencoin regtest: pas de pair" >&2; exit 1
