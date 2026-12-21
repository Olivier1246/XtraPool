"""Lab stand-in for Miningcore's public API, with one pool, for trying the pages of a pool
that runs beside Miningcore (FIZZY) next to an ordinary one. Usage: fzy_api_stub.py PORT
It answers /api/pools with one Monero PPLNS pool ("xmr1") and every other route with an
empty list: enough for the home page, the miner page and the totals of the website."""
import http.server, json, sys, time

def pools():
    now = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(time.time() - 600))
    return {"pools": [{
        "id": "xmr1", "coin": {"type": "XMR", "symbol": "XMR", "name": "Monero", "family": "cryptonote", "algorithm": "RandomX"},
        "ports": {"3337": {"difficulty": 10000}}, "poolFeePercent": 1,
        "paymentProcessing": {"enabled": True, "minimumPayment": 0.1, "payoutScheme": "PPLNS"},
        "poolStats": {"connectedMiners": 2, "poolHashrate": 1500, "sharesPerSecond": 0.2},
        "networkStats": {"networkHashrate": 2500000000, "networkDifficulty": 300000000000, "blockHeight": 100,
                         "lastNetworkBlockTime": now, "connectedPeers": 8},
        "totalBlocks": 3, "totalPaid": 1.5, "totalConfirmedBlocks": 2, "totalPendingBlocks": 1,
        "lastPoolBlockTime": now, "poolEffort": 0.42}]}

class Api(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        path = self.path.split("?")[0].rstrip("/")
        body = json.dumps(pools() if path == "/api/pools" else []).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def log_message(self, *args):
        pass

http.server.ThreadingHTTPServer.allow_reuse_address = True
http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Api).serve_forever()
