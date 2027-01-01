#!/usr/bin/env python3
"""xtrapool-imoney-front: the figures of an Internet Money (IMN) pool, for XtraPool's site.

The pool itself is the Internet Money project's own program ("imoney-stratum --pool"). It
publishes counters only (/api/stats, /api/miner/ADDRESS), in a shape of its own. This front
runs beside it, on the machine of the node, and publishes ONE document in the shape
XtraPool already reads for its own pools (xtrapool-canary, xtrapool-covenant):

    GET /pool/stats            the pool, its two ports, its latest blocks and payments
    GET /pool/miner/ADDRESS    what the pool owes and has paid to one address

It only reads: the pool's status port, and the node's HTTP API (both on 127.0.0.1). It
holds no key, signs nothing and writes no file. Python 3 standard library only.

What the project's pool does not tell, and this front therefore cannot show:
  - the computers of an address and their shares (only a rate per address);
  - anything about the solo port (that program has no figures without --pool);
  - which miner found a block, and the blocks the network merged as "red" one by one
    (only their count);
  - amounts still maturing.
Blocks and payments are rebuilt from the history of the pool's own address on the node:
a "reward" line is a block the network paid to the pool, a "sent" line is a payment run.
A block's height is worked out from its confirmations, and what is shown as its hash is
the identifier of its reward (the node gives no more for an address).
"""

import json
import os
import re
import sys
import threading
import time
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

VERSION = "0.1.0"
ATOMS = 100_000_000
# The pool credits a block once its reward is 30 blocks deep (imoney-stratum, REWARD_DEPTH).
CREDIT_DEPTH = 30
ADDRESS = re.compile(r"^imn(test)?:[a-z0-9]{40,90}$")
TXID = re.compile(r"^[0-9a-f]{64}$")


def setting(name, default=""):
    return os.environ.get(name, default).strip()


def port_of(name):
    value = setting(name, "0")
    if not value.isdigit() or not (value == "0" or 1024 <= int(value) <= 65535):
        sys.exit("xtrapool-imoney-front: %s must be a port between 1024 and 65535" % name)
    return int(value)


LISTEN = setting("IMONEY_FRONT_LISTEN", "127.0.0.1:8662")
NODE = setting("IMONEY_NODE", "http://127.0.0.1:18556").rstrip("/")
POOL = setting("IMONEY_POOL_STATUS", "http://127.0.0.1:18558").rstrip("/")
PORT = port_of("IMONEY_PORT")
SOLO_PORT = port_of("IMONEY_SOLO_PORT")
FEE = setting("IMONEY_FEE", "1")
MIN_PAYOUT = setting("IMONEY_MIN_PAYOUT", "1")
for url in (NODE, POOL):
    if not re.match(r"^http://127\.0\.0\.1:[0-9]{2,5}$", url):
        sys.exit("xtrapool-imoney-front: the node and the pool are read on 127.0.0.1 only (%s)" % url)


def amount(atoms):
    """Atoms as decimal text, the way XtraPool's other pools write amounts."""
    atoms = int(atoms) if isinstance(atoms, (int, float)) and not isinstance(atoms, bool) and atoms > 0 else 0
    return "%d.%08d" % (atoms // ATOMS, atoms % ATOMS)


def read(url, timeout=4):
    """A JSON document from the pool or the node; None when it does not answer."""
    try:
        with urllib.request.urlopen(url, timeout=timeout) as answer:
            if answer.status != 200:
                return None
            return json.loads(answer.read(4_000_000).decode("utf-8"))
    except (urllib.error.URLError, OSError, ValueError):
        return None


def whole(value):
    return int(value) if isinstance(value, (int, float)) and not isinstance(value, bool) and value >= 0 else 0


class Figures:
    """Builds the documents, and keeps them a few seconds so that many readers cost one read."""

    def __init__(self):
        self.lock = threading.Lock()
        self.stats_at = 0.0
        self.stats_doc = None
        self.paid_to = {}          # address -> its latest payments, newest first
        self.tx_outputs = {}       # txid -> outputs of a payment run already read (never changes)
        self.miners = {}           # address -> (time, document)

    def payment_outputs(self, txid, pool_address):
        known = self.tx_outputs.get(txid)
        if known is not None:
            return known
        tx = read("%s/api/v1/tx/%s" % (NODE, txid))
        if not isinstance(tx, dict) or tx.get("status") in (None, "not_found"):
            return None
        outputs = []
        for out in tx.get("outputs") if isinstance(tx.get("outputs"), list) else []:
            if not isinstance(out, dict) or out.get("token") is not None:
                continue
            address = out.get("address")
            if isinstance(address, str) and ADDRESS.match(address) and address != pool_address:
                outputs.append((address, whole(out.get("amount_atoms"))))
        if tx.get("status") == "confirmed":
            if len(self.tx_outputs) > 2000:
                self.tx_outputs.clear()
            self.tx_outputs[txid] = outputs
        return outputs

    def build(self):
        info = read(NODE + "/api/v1/info")
        node = read(NODE + "/api/v1/stats") if isinstance(info, dict) else None
        pool = read(POOL + "/api/stats")
        info = info if isinstance(info, dict) else {}
        node = node if isinstance(node, dict) else {}
        pool_up = isinstance(pool, dict)
        pool = pool if pool_up else {}
        network = info.get("network") if isinstance(info.get("network"), str) else ""
        tip = whole(info.get("virtual_blue_score"))
        peers = whole(node.get("peers"))

        paused = None
        if not info:
            paused = "the node does not answer"
        elif not pool_up:
            paused = "the pool does not answer"
        elif network != "devnet" and peers == 0:
            paused = "the node has no peer"

        pool_address = pool.get("pool_address") if isinstance(pool.get("pool_address"), str) else ""
        blocks, payments, paid_to, rewards = [], [], {}, []
        if pool_address and ADDRESS.match(pool_address):
            history = read("%s/api/v1/address/%s/history?limit=300" % (NODE, pool_address), timeout=8)
            items = history.get("items") if isinstance(history, dict) and isinstance(history.get("items"), list) else []
            for item in items:
                if not isinstance(item, dict) or not isinstance(item.get("tx_id"), str) or not TXID.match(item["tx_id"]):
                    continue
                when = whole(item.get("timestamp_ms")) // 1000
                confirmations = whole(item.get("confirmations"))
                height = tip - confirmations + 1 if tip and confirmations else 0
                if item.get("kind") == "reward":
                    received = whole(item.get("received_atoms"))
                    rewards.append(received)
                    if len(blocks) < 50:
                        blocks.append({
                            "height": max(height, 0), "hash": item["tx_id"], "time": when, "finder": "",
                            "reward": amount(received), "mode": "pplns",
                            "status": "confirmed" if confirmations >= CREDIT_DEPTH else "pending", "parts": 0,
                        })
                elif item.get("kind") == "sent" and len(payments) < 50:
                    outputs = self.payment_outputs(item["tx_id"], pool_address)
                    for address, atoms in outputs or []:
                        row = {"time": when, "address": address, "amount": amount(atoms), "fee": "0.00000000",
                               "txid": item["tx_id"], "height": max(height, 0), "settled": confirmations >= 10}
                        if len(payments) < 50:
                            payments.append(row)
                        mine = paid_to.setdefault(address, [])
                        if len(mine) < 20:
                            mine.append(row)

        # What a block pays the pool: what the network really paid for its latest blocks
        # (on the main network the rules keep a part for the project); else the node's figure.
        plain = sorted(rewards[:20])
        reward = plain[len(plain) // 2] if plain else int(round(float(node.get("block_reward_imn") or 0) * ATOMS))

        modes = {"pplns": {"port": PORT, "hashrate": float(pool.get("hashrate_hps") or 0),
                           "miners": whole(pool.get("miners")), "workers": whole(pool.get("miners"))}}
        if SOLO_PORT:
            modes["solo"] = {"port": SOLO_PORT, "hashrate": 0, "miners": 0, "workers": 0}
        fee = pool.get("fee_percent")
        doc = {
            "pool": "xtrapool-imoney-front", "version": VERSION, "coin": "IMN", "network": network,
            "algorithm": "hallmark", "paused": paused, "payouts": pool_up, "proxy_protocol": False,
            "fee_percent": fee if isinstance(fee, (int, float)) and not isinstance(fee, bool) else float(FEE),
            "min_payout": amount(pool.get("min_payout_atoms")) if pool_up else "%.8f" % float(MIN_PAYOUT),
            "confirmations": CREDIT_DEPTH, "block_reward": amount(reward),
            "modes": modes,
            # The solo port is the same program without --pool: it publishes no figure.
            "solo_figures": False,
            "network_height": tip, "network_difficulty": float(node.get("difficulty") or 0),
            "network_hashrate": float(node.get("hashrate_hps") or 0), "node_peers": peers,
            "blocks": blocks,
            "blocks_pending": whole(pool.get("blocks_maturing")), "blocks_confirmed": whole(pool.get("blocks_rewarded")),
            "blocks_orphaned": whole(pool.get("blocks_unpaid")), "blocks_found": whole(pool.get("blocks_found")),
            "owed": amount(pool.get("owed_atoms")), "pending": "0.00000000", "paid": amount(pool.get("paid_atoms")),
            "payment_fee": "0.00000000", "payout_interval": 0, "payments_to_check": 0,
            "payments": payments, "pool_address": pool_address,
            "pool_program": "imoney-stratum", "uptime": whole(pool.get("uptime_seconds")),
        }
        return doc, paid_to

    def stats(self):
        with self.lock:
            if self.stats_doc is None or time.time() - self.stats_at > 8:
                self.stats_doc, self.paid_to = self.build()
                self.stats_at = time.time()
            return self.stats_doc

    def miner(self, address):
        self.stats()
        with self.lock:
            kept = self.miners.get(address)
            if kept and time.time() - kept[0] < 5:
                return kept[1]
            if len(self.miners) > 5000:
                self.miners.clear()
            payments = list(self.paid_to.get(address, []))
        try:
            with urllib.request.urlopen("%s/api/miner/%s" % (POOL, address), timeout=4) as answer:
                said = json.loads(answer.read(100_000).decode("utf-8"))
        except urllib.error.HTTPError as refused:
            # The pool checks the address itself (its checksum): 404 is "not an address".
            return False if refused.code in (400, 404) else None
        except (urllib.error.URLError, OSError, ValueError):
            return None
        if not isinstance(said, dict):
            return None
        doc = {
            "address": address, "hashrate": float(said.get("hashrate_hps") or 0),
            "balance": amount(said.get("balance_atoms")), "pending": amount(said.get("being_paid_atoms")),
            "paid": amount(said.get("paid_atoms")), "fees": "0.00000000",
            # The project's pool keeps no list of computers.
            "workers": [], "workers_known": False,
            "payments": [{k: p[k] for k in ("time", "amount", "fee", "txid", "height")} for p in payments],
            "payment_to_check": False,
        }
        with self.lock:
            self.miners[address] = (time.time(), doc)
        return doc


FIGURES = Figures()


class Handler(BaseHTTPRequestHandler):
    server_version = "xtrapool-imoney-front/" + VERSION
    protocol_version = "HTTP/1.1"
    timeout = 10

    def log_message(self, *_):   # the site reads these every few seconds: no line per request
        pass

    def answer(self, status, doc):
        body = json.dumps(doc, separators=(",", ":")).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        path = self.path.split("?", 1)[0]
        if len(self.path) > 300:
            return self.answer(414, {"error": "too long"})
        if path == "/pool/stats":
            return self.answer(200, FIGURES.stats())
        if path.startswith("/pool/miner/"):
            address = path[len("/pool/miner/"):]
            if not ADDRESS.match(address):
                return self.answer(400, {"error": "not an Internet Money address"})
            doc = FIGURES.miner(address)
            if doc is False:
                return self.answer(400, {"error": "not an Internet Money address"})
            return self.answer(200, doc) if doc else self.answer(503, {"error": "the pool does not answer"})
        return self.answer(404, {"error": "not found"})

    def refuse(self):
        self.answer(405, {"error": "read-only"})

    do_POST = do_PUT = do_DELETE = do_PATCH = refuse


def main():
    host, _, port = LISTEN.rpartition(":")
    if not re.match(r"^[0-9]{1,3}(\.[0-9]{1,3}){3}$", host) or not port.isdigit():
        sys.exit("xtrapool-imoney-front: IMONEY_FRONT_LISTEN must be ADDRESS:PORT (%s)" % LISTEN)
    if not PORT:
        sys.exit("xtrapool-imoney-front: IMONEY_PORT (the miners' port) is not set")
    server = ThreadingHTTPServer((host, int(port)), Handler)
    server.daemon_threads = True
    print("xtrapool-imoney-front %s: http://%s/pool/stats (pool %s, node %s)" % (VERSION, LISTEN, POOL, NODE), flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
