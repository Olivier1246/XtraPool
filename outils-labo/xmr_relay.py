#!/usr/bin/env python3
"""LAB ONLY. Relay in front of a Monero regtest node.

Miningcore refuses Monero's private test network ("fakechain"), opens mining only on a
node that has a peer and pays only through a node that has two. A regtest node is none of
these. This relay forwards everything unchanged, except the answer to get_info:
"fakechain" becomes "mainnet" (regtest uses mainnet address prefixes) and a node without
peer reports two. Never use it outside the lab.
Usage: xmr_relay.py LISTEN_PORT NODE_PORT
"""
import http.server, json, sys, urllib.request

LISTEN, NODE = int(sys.argv[1]), int(sys.argv[2])
OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))

class Relay(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        request = urllib.request.Request(f"http://127.0.0.1:{NODE}{self.path}", data=body,
                                         headers={"Content-Type": "application/json"})
        try:
            with OPENER.open(request, timeout=30) as reply:
                status, answer = reply.status, reply.read()
        except urllib.error.HTTPError as e:
            status, answer = e.code, e.read()
        except OSError:
            status, answer = 502, b""
        try:
            if json.loads(body).get("method") == "get_info":
                data = json.loads(answer)
                result = data.get("result", {})
                if result.get("nettype") == "fakechain":
                    result["nettype"] = "mainnet"; result["mainnet"] = True
                if result.get("outgoing_connections_count", 0) + result.get("incoming_connections_count", 0) == 0:
                    result["outgoing_connections_count"] = 2
                answer = json.dumps(data).encode()
        except (ValueError, AttributeError):
            pass
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(answer)))
        self.end_headers()
        self.wfile.write(answer)
    def log_message(self, *args):
        pass

http.server.ThreadingHTTPServer(("127.0.0.1", LISTEN), Relay).serve_forever()
