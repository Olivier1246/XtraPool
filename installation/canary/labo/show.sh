#!/bin/bash
cd /tmp/cpool-lab || exit 1
echo "=== pool.log (fin)"; tail -n ${1:-10} pool.log | cut -c1-150
echo "=== stats"; curl -s -m 5 http://127.0.0.1:23346/pool/stats | python3 -c '
import json,sys; s=json.load(sys.stdin)
print("  paused=%s height=%s netdiff=%s reward=%s" % (s["paused"],s["network_height"],s["network_difficulty"],s["block_reward"]))
print("  modes:", {k:(v["miners"],v["workers"],round(v["hashrate"],1)) for k,v in s["modes"].items()})
print("  blocs: en attente %s, confirmés %s, orphelins %s | dû %s, en attente %s, payé %s, gardé %s, à vérifier %s" % (s["blocks_pending"],s["blocks_confirmed"],s["blocks_orphaned"],s["owed"],s["pending"],s["paid"],s["kept"],s["payments_to_check"]))
print("  derniers blocs:",[(b["height"],b["mode"],b["status"][:4],b["worker"]) for b in s["blocks"][:8]])
print("  derniers paiements:",[(p["address"][8:14],p["amount"],p["fee"]) for p in s["payments"][:4]])'
for m in m1 m2; do echo "=== $m"; curl -s -m 5 "http://127.0.0.1:23346/pool/miner/$(cat $m.txt)" | python3 -c '
import json,sys; s=json.load(sys.stdin); print("  ",{k:s[k] for k in ("balance","pending","paid","fees","payment_to_check")}, [(w["worker"],w["mode"],round(w["hashrate"],1),w["difficulty"],w["accepted"],w["rejected"]) for w in s["workers"]], len(s["payments"]),"paiements")'; done
echo "=== hauteurs A/B, pairs A"; ./canary rpc getblockcount --network devnet --datadir A --rpc-port 28421 | tr '\n' ' '; ./canary rpc getblockcount --network devnet --datadir B --rpc-port 28422 | tr '\n' ' '; ./canary rpc getnetworkinfo --network devnet --datadir A --rpc-port 28421 | grep '"peers"'
