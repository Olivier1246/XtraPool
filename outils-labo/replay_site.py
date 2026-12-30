"""Lab only: serves the website with answers recorded from a real server, to look at a page
with real figures (long names, many coins) without reaching that server.

Usage: replay_site.py PORT CAPTURE.json SITE_DIR
CAPTURE.json maps each path asked by the page ("/site.json", "/api/pools",
"/api/pools/btc-solo/blocks?page=0&pageSize=100", "/fizzy/stats"...) to [status, body].
It holds addresses of miners: it is not kept in the repository. The pages are sent with the
content policy of the real site."""
import json,sys,os
from http.server import ThreadingHTTPServer,BaseHTTPRequestHandler
CAP=json.load(open(sys.argv[2])); ROOT=sys.argv[3]
CSP="default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'self'; frame-ancestors 'none'"
T={'.html':'text/html; charset=utf-8','.js':'application/javascript','.css':'text/css','.svg':'image/svg+xml','.json':'application/json'}
class H(BaseHTTPRequestHandler):
    def log_message(self,*a): pass
    def do_GET(self):
        p=self.path
        if p in CAP and CAP[p][0]==200: body=CAP[p][1].encode(); ct='application/json'
        else:
            f=p.split('?')[0]; f='/index.html' if f=='/' else f
            fp=os.path.join(ROOT,f.lstrip('/'))
            if os.path.isfile(fp) and '..' not in f: body=open(fp,'rb').read(); ct=T.get(os.path.splitext(fp)[1],'application/octet-stream')
            else:
                self.send_response(404); self.end_headers(); return
        self.send_response(200); self.send_header('Content-Type',ct); self.send_header('Content-Security-Policy',CSP); self.send_header('Content-Length',str(len(body))); self.end_headers(); self.wfile.write(body)
ThreadingHTTPServer(('127.0.0.1',int(sys.argv[1])),H).serve_forever()
