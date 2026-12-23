"""Lab stand-in for nginx in front of the website, with the pools that run beside
Miningcore: serves the site's files, site.json (written by the administration service),
external.json (written by the installer), forwards /api/v1/ to xtrapool-api, the rest of
/api/ to Miningcore, and each path of the public API's settings ("sources") to its local
address, as the relays of installation/nginx/locations/ do.

Usage: ext_lab_site.py PORT UI_DIR SITE_JSON EXTERNAL_JSON API_JSON"""
import http.client, http.server, json, sys, urllib.parse

PORT, UI_DIR, SITE_JSON, EXTERNAL_JSON, API_JSON = int(sys.argv[1]), *sys.argv[2:6]

CSP = ("default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; "
       "base-uri 'none'; form-action 'self'; frame-ancestors 'none'")

def forward(url, host=None):
    parts = urllib.parse.urlsplit(url)
    conn = http.client.HTTPConnection(parts.hostname, parts.port, timeout=10)
    conn.request("GET", parts.path or "/", headers={"Host": host or parts.netloc})
    answer = conn.getresponse()
    return answer.status, answer.read()

class Handler(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=UI_DIR, **kwargs)
    def do_GET(self):
        path = self.path.split("?")[0]
        settings = json.load(open(API_JSON))
        try:
            if path == "/site.json":
                return self._send(200, open(SITE_JSON, "rb").read())
            if path == "/external.json":
                return self._send(200, open(EXTERNAL_JSON, "rb").read())
            if path in settings.get("sources", {}):
                source = settings["sources"][path]
                return self._send(*forward(source["url"], source.get("host")))
            if path.startswith("/api/v1"):
                return self._send(*forward("http://" + settings["listen"] + path))
            if path.startswith("/api/"):
                return self._send(*forward(settings["miningcore"] + path))
        except OSError:
            return self._send(502, b'{"error":"unreachable"}')
        return super().do_GET()
    def end_headers(self):
        # The policy nginx sends with the website (installation/nginx/xtrapool.conf), so a
        # page that needs more than it allows fails here as it would on the server.
        self.send_header("Content-Security-Policy", CSP)
        super().end_headers()
    def _send(self, status, body):
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def log_message(self, *args):
        pass

http.server.ThreadingHTTPServer.allow_reuse_address = True
http.server.ThreadingHTTPServer(("127.0.0.1", PORT), Handler).serve_forever()
