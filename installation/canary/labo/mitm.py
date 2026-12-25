#!/usr/bin/env python3
# Sits between one real miner and the pool. For the first share of the miner it sends, in
# this order: the same nonce with the vector negated (a true short vector of the lattice,
# but not the one the search returns), the true share, the true share again. Then it sends
# shares the pool must refuse, until the pool closes the connection.
import json, socket, sys, threading
listen, pool_port = int(sys.argv[1]), int(sys.argv[2])
srv = socket.socket(); srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); srv.bind(("127.0.0.1", listen)); srv.listen(1)
miner, _ = srv.accept(); pool = socket.create_connection(("127.0.0.1", pool_port))
mf, pf = miner.makefile("rwb", buffering=0), pool.makefile("rwb", buffering=0)
answers = {}; got = threading.Event(); state = {"tampering": False, "closed": False}
def from_pool():
    for line in pf:
        m = json.loads(line)
        if state["tampering"] and m.get("id") in ("neg", "dup", "true") or str(m.get("id", "")).startswith("bad"):
            answers[m["id"]] = m; got.set(); continue
        try: mf.write(line)
        except OSError: pass
    state["closed"] = True; got.set()
threading.Thread(target=from_pool, daemon=True).start()
def ask(mid, params):
    got.clear(); pf.write((json.dumps({"id": mid, "method": "mining.submit", "params": params}) + "\n").encode())
    while mid not in answers and not state["closed"]: got.wait(5)
    return answers.get(mid, {"error": "connection closed by the pool"})
done = False
for line in mf:
    m = json.loads(line)
    if m.get("method") == "mining.submit" and not done:
        done = True; state["tampering"] = True
        user, job, nonce, vec = m["params"]
        zero = ",".join("0" for _ in vec.split(","))
        if sys.argv[3] == "kick":
            n = 0; last = None
            while not state["closed"] and n < 60:
                n += 1; last = ask("bad%d" % (10 + n), [user, job, "%016x" % (int(nonce, 16) + n), zero]).get("error")
            print("vecteurs nuls       : %d envoyés, dernier refus : %s ; connexion fermée par la pool : %s" % (n, last, state["closed"]))
            break
        neg = ",".join(str(-int(x)) for x in vec.split(","))
        print("vecteur opposé      :", ask("neg", [user, job, nonce, neg]).get("error"))
        print("tâche inconnue      :", ask("bad1", [user, "zzzz", nonce, vec]).get("error"))
        print("nonce trop court    :", ask("bad2", [user, job, "12", vec]).get("error"))
        other = "%016x" % (int(nonce, 16) ^ (1 << 60))
        print("autre extranonce    :", ask("bad3", [user, job, other, vec]).get("error"))
        print("vecteur illisible   :", ask("bad4", [user, job, nonce, "a,b"]).get("error"))
        print("vecteur nul         :", ask("bad5", [user, job, nonce, zero]).get("error"))
        r = ask("true", [user, job, nonce, vec]); print("vraie part          :", r.get("result"), r.get("error"))
        print("la même, rejouée    :", ask("dup", [user, job, nonce, vec]).get("error"))
        break
    pf.write(line)
