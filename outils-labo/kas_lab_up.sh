#!/bin/bash
# Lab: Kaspa on a private chain ("simnet"), with the official programs: two rusty-kaspa
# nodes (the second one is the peer Miningcore requires, and holds nothing else) and two
# wallet services of the Go kaspawallet (the pool's, and one that stands for the miners).
# Node 1: gRPC 127.0.0.1:16510, p2p 127.0.0.1:16511. Node 2: gRPC 127.0.0.1:16520, p2p 127.0.0.1:16521.
# Programs expected in /home/claude/pool/kas/bin: kaspad (rusty-kaspa v2.1.0), kaspawallet
# and kaspaminer (kaspanet/kaspad v0.12.23). Wallet files in /home/claude/pool/kas/wallet.
set -u
K=/home/claude/pool/kas
mkdir -p "$K/data1" "$K/data2" "$K/log"
up() { ss -ltn 2>/dev/null | grep -q "127.0.0.1:$1 "; }
if ! up 16510; then
  setsid nohup "$K/bin/kaspad" --simnet --utxoindex --enable-unsynced-mining --yes \
    --appdir "$K/data1" --nologfiles --disable-upnp --nodnsseed --ram-scale=0.3 \
    --rpclisten=127.0.0.1:16510 --listen=127.0.0.1:16511 \
    > "$K/log/node1.log" 2>&1 < /dev/null &
fi
for i in $(seq 1 40); do up 16511 && break; sleep 0.5; done
if ! up 16520; then
  setsid nohup "$K/bin/kaspad" --simnet --utxoindex --enable-unsynced-mining --yes \
    --appdir "$K/data2" --nologfiles --disable-upnp --nodnsseed --ram-scale=0.3 \
    --rpclisten=127.0.0.1:16520 --listen=127.0.0.1:16521 --connect=127.0.0.1:16511 \
    > "$K/log/node2.log" 2>&1 < /dev/null &
fi
for i in $(seq 1 40); do up 16520 && break; sleep 0.5; done
up 16510 && up 16520 && echo "kaspa nodes up" || { echo "kaspa nodes NOT up"; tail -5 "$K/log/node1.log" "$K/log/node2.log"; exit 1; }
# Wallet daemons (Go kaspawallet): pool wallet on 127.0.0.1:8082, miners' wallet on 127.0.0.1:8083.
W="$K/wallet"
if ! ss -ltn | grep -q ":8082 "; then
  setsid nohup "$K/bin/kaspawallet" start-daemon --simnet -f "$W/keys-pool.json" -s 127.0.0.1:16510 -l 127.0.0.1:8082 > "$K/log/wallet-pool.log" 2>&1 < /dev/null &
fi
if ! ss -ltn | grep -q ":8083 "; then
  setsid nohup "$K/bin/kaspawallet" start-daemon --simnet -f "$W/keys-miner.json" -s 127.0.0.1:16520 -l 127.0.0.1:8083 > "$K/log/wallet-miner.log" 2>&1 < /dev/null &
fi
for i in $(seq 1 40); do ss -ltn | grep -q ":8082 " && ss -ltn | grep -q ":8083 " && break; sleep 0.5; done
ss -ltn | grep -q ":8082 " && ss -ltn | grep -q ":8083 " && echo "kaspa wallets up" || { echo "kaspa wallets NOT up"; tail -5 "$K/log/wallet-pool.log" "$K/log/wallet-miner.log"; exit 1; }
# A node calls itself synchronised only while its last block is recent: a private chain
# stands still between two sessions, so a few blocks are mined to an address of the
# miners' wallet. Miningcore waits for a synchronised node before it opens the ports.
. /home/claude/pool/kas.addrs.env
timeout 60 "$K/bin/kaspaminer" --simnet -s 127.0.0.1:16510 --miningaddr "$KAS_SEED" --mine-when-not-synced -n 10 > /dev/null 2>&1
"$K/bin/kaspactl" -s 127.0.0.1:16510 --simnet -a GetInfo 2>/dev/null | grep -q '"isSynced": true' && echo "kaspa node synchronised" || echo "kaspa node NOT synchronised"
