"""Lab stand-in for the relay of the FIZZY pool's machine: answers /pool/stats and
/node/info with what the real pool and its node answered on the server on 21/12/2026
(lists emptied, addresses blanked). For trying the administration pages of the pools that
run beside Miningcore without a FIZZY chain. Usage: ext_fizzy_stub.py PORT [paused]
With "paused", the pool says its payouts are off, as it does when its wallet is locked."""
import http.server, json, sys

STATS = {"name": "FIZZY pool", "version": "2.1.0", "network": "mainnet", "ticker": "FZY", "height": 90,
         "address": "FZY" + "0" * 40, "hashrate": {"fizzy": 0.0, "rx": 9740.603333333333},
         "miners": 1, "workers": 1, "fee": 1.0, "payout_min": 1.0, "confirmations": 10, "pplns": 2,
         "tx_fee": 2.0, "dev_fee": 2.0, "payouts": True, "payout_note": "", "diffs": {"rx": 21011223},
         "stats": {"shares": 3093, "stale": 9, "invalid": 0, "dup": 0, "blocks": 50, "orphaned": 0},
         "owed": 0.0, "pending": 494.66578288, "paid": 1927.58714704, "blocks": [], "payments": []}
NODE = {"name": "FIZZY", "ticker": "FZY", "network": "mainnet", "dev_fee": 2.0, "height": 90,
        "work": 477551174, "diff": 21011223, "diffs": {"fizzy": 3723419, "rx": 21011223},
        "mempool": 1, "peers": [], "version": "2.1.0"}
if len(sys.argv) > 2 and sys.argv[2] == "paused":
    STATS.update(payouts=False, payout_note="wallet locked")

class Relay(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        doc = {"/pool/stats": STATS, "/node/info": NODE}.get(self.path.split("?")[0])
        body = json.dumps(doc if doc is not None else {"error": "not found"}).encode()
        self.send_response(200 if doc is not None else 404)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def log_message(self, *args):
        pass

http.server.ThreadingHTTPServer.allow_reuse_address = True
http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Relay).serve_forever()
