#!/usr/bin/env python3
"""Lab stand-in for the HTTPS reverse proxy: serves the website files, the public
site.json written by the administration service, and forwards /api/ to Miningcore.
Usage: ui_server.py PORT UI_DIR SITE_JSON [API_BASE]"""
import http.server, sys, urllib.request, urllib.error, functools

PORT, UI_DIR, SITE_JSON = int(sys.argv[1]), sys.argv[2], sys.argv[3]
API = sys.argv[4] if len(sys.argv) > 4 else "http://127.0.0.1:4000"

class Handler(http.server.SimpleHTTPRequestHandler):
    def do_GET(self):
        if self.path.split("?")[0] == "/site.json":
            return self._send(200, open(SITE_JSON, "rb").read(), "application/json")
        if self.path.startswith("/api/"):
            try:
                with urllib.request.urlopen(API + self.path, timeout=10) as r:
                    return self._send(r.status, r.read(), "application/json")
            except urllib.error.HTTPError as e:
                return self._send(e.code, e.read(), "application/json")
            except OSError:
                return self._send(502, b'{"error":"api unreachable"}', "application/json")
        return super().do_GET()

    def _send(self, status, body, ctype):
        self.send_response(status)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass

http.server.ThreadingHTTPServer(("127.0.0.1", PORT), functools.partial(Handler, directory=UI_DIR)).serve_forever()
