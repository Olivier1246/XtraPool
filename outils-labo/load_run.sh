#!/bin/bash
# load_run.sh N HOLD : N idle Stratum connections on the Bitcoin PPLNS port, one new block
# generated while they are connected. Prints Miningcore memory and CPU around the run.
cd "$(dirname "$0")/.."; R=$PWD; . ./addrs.all.env; N=$1; HOLD=$((N / 80 + 45))
P=$(ps -C Miningcore -o pid= | tr -d ' ')
pss(){ awk '/^Pss:/{s+=$2} END{printf "%.0f", s/1024}' /proc/$P/smaps_rollup; }
cpu(){ awk '{print $14+$15}' /proc/$P/stat; }
echo "avant: mémoire $(pss) Mo, threads $(ls /proc/$P/task | wc -l), descripteurs $(ls /proc/$P/fd | wc -l)"
python3 tools/stratum_load.py 127.0.0.1 3042 "$M1" "$N" "$HOLD" > /tmp/load.out 2>&1 &
sleep $((HOLD - 15)); C0=$(cpu); T0=$(date +%s.%N)
echo "avec $N connexions: mémoire $(pss) Mo, descripteurs $(ls /proc/$P/fd | wc -l)"
btc/bin/bitcoin-cli -datadir=$R/btcdata generatetoaddress 1 "$POOL" >/dev/null
sleep 8; C1=$(cpu); T1=$(date +%s.%N)
echo "CPU Miningcore pendant la diffusion du nouveau bloc: $(echo "($C1 - $C0) / ($T1 - $T0)" | bc -l | cut -c1-5) % d'un cœur"
wait; cat /tmp/load.out | tail -1
sleep 5; echo "après: mémoire $(pss) Mo, descripteurs $(ls /proc/$P/fd | wc -l), Miningcore en vie $(ps -C Miningcore -o pid= | wc -l)"
