"""Stand-in for Miningcore, for trying the administration pages without a node.

Usage: fake_miningcore.py CONFIG.json API_PORT
Reads the configuration the administration service generated, lists the enabled pools on
/api/pools (with their ports, as the real API does) and opens their mining ports: this is
all the service checks after a restart. A port whose starting difficulty is 666 makes it
refuse to start, to exercise the way back. It validates nothing else and mines nothing.
"""
import http.server, json, socket, sys, threading
cfg = json.load(open(sys.argv[1])); api_port = int(sys.argv[2])
pools = [p for p in cfg["pools"] if p.get("enabled")]
for p in pools:
    for s in p.get("ports", {}).values():
        if s.get("difficulty") == 666: sys.exit("refused: difficulty 666")
def accept_forever(s):
    while True: s.accept()[0].close()
for p in pools:
    if p.get("enableInternalStratum"):
        for port in p.get("ports", {}):
            s = socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); s.bind(("127.0.0.1", int(port))); s.listen(8)
            threading.Thread(target=accept_forever, args=(s,), daemon=True).start()
body = json.dumps({"pools": [{"id": p["id"], "ports": p.get("ports")} for p in pools]}).encode()
class Api(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200); self.send_header("Content-Type", "application/json"); self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body)
    def log_message(self, *a): pass
http.server.HTTPServer.allow_reuse_address = True
http.server.HTTPServer(("127.0.0.1", api_port), Api).serve_forever()
