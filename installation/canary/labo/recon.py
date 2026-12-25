#!/usr/bin/env python3
# Compares the pool's register with the two wallets of the lab chain.
import json, subprocess, sys
def bal(d, port):
    out = subprocess.run(["./canary", "rpc", "getbalance", "--network", "devnet", "--datadir", d, "--rpc-port", port], capture_output=True, text=True).stdout
    return json.loads(out)["feathers"]
s = json.load(open("state.json"))
live = [b for b in s["blocks"] if b["status"] != "orphaned"]
rewards = sum(b["reward"] for b in live)
pending = sum(v for b in live if b["status"] == "pending" for _, v in b["credits"])
pending_fee = sum(b["fee"] for b in live if b["status"] == "pending")
owed = sum(a["balance"] for a in s["accounts"].values()); paid = sum(a["paid"] for a in s["accounts"].values()); fees = sum(a["fees"] for a in s["accounts"].values())
A, B = bal("A", "28421"), bal("B", "28422")
f = lambda v: "%.8f" % (v / 1e8)
print("blocs comptés: %d (orphelins %d) ; récompenses %s" % (len(live), len(s["blocks"]) - len(live), f(rewards)))
print("registre : payé %s + frais réseau %s + dû %s + en attente %s + gardé %s + part de la pool en attente %s = %s" % (f(paid), f(fees), f(owed), f(pending), f(s["kept"]), f(pending_fee), f(paid + fees + owed + pending + s["kept"] + pending_fee)))
print("chaîne   : portefeuille des mineurs %s ; portefeuille de la pool %s ; somme %s" % (f(B), f(A), f(A + B)))
print("mineurs payés == portefeuille des mineurs :", paid == B, "| écart", paid - B)
print("portefeuille de la pool == dû + en attente + gardé + part de la pool en attente :", A == owed + pending + s["kept"] + pending_fee, "| écart", A - (owed + pending + s["kept"] + pending_fee))
print("paiements à vérifier :", len(s["unresolved"]), "| paiement en cours :", s["intent"])
