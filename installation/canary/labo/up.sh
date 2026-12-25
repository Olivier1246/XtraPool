#!/bin/bash
# Lab: private devnet chain, two nodes, the pool on node A, all on 127.0.0.1, as "nobody".
set -u
LAB=/tmp/cpool-lab
cd "$LAB" || exit 1
pkill -u nobody -x canary 2>/dev/null; pkill -u nobody -x xtrapool-canary 2>/dev/null; sleep 1
rm -rf A B *.log state.json* *.txt
echo 'labo-pool-0001' > pwA; echo 'labo-mineur-0001' > pwB
./canary wallet create --datadir A --network devnet --password-file pwA >/dev/null 2>&1
./canary wallet create --datadir B --network devnet --password-file pwB >/dev/null 2>&1
nohup ./canary node --network devnet --datadir A --listen-public --rpc-port 28421 --rpc-password rpcA > A.log 2>&1 &
sleep 3
nohup ./canary node --network devnet --datadir B --seed 127.0.0.1:18420 --rpc-port 28422 --rpc-password rpcB > B.log 2>&1 &
sleep 5
A() { ./canary rpc "$@" --network devnet --datadir A --rpc-port 28421 2>&1; }
B() { ./canary rpc "$@" --network devnet --datadir B --rpc-port 28422 2>&1; }
A getreceivingaddress | tr -d '"\n ' > pool.txt
B getreceivingaddress | tr -d '"\n ' > m1.txt
B unlock labo-mineur-0001 >/dev/null
B getnewaddress | tr -d '"\n ' > m2.txt
B lock >/dev/null
echo "pool $(cut -c1-22 pool.txt)  m1 $(cut -c1-22 m1.txt)  m2 $(cut -c1-22 m2.txt)"
echo "pairs A: $(A getnetworkinfo | grep -c '"peers": 1')"
