# Checks of the administration behind nginx installed with "--behind-proxy", in headless Chrome,
# with the real xtrapool-admin:
#  A. through a local port forwarded to nginx's local port, as "ssh -L 9090:127.0.0.1:PORT"
#     does (plain HTTP on localhost: the session cookie is marked Secure);
#  B. through Caddy, in HTTPS (lab certificate, name mapped to 127.0.0.1).
#
# Usage: behind_proxy_admin_check.py NAME PORT PASSWORD
#   NAME      name of the pool in Caddy and nginx (lab: xtrapool.test)
#   PORT      local port of nginx (lab: 8080)
#   PASSWORD  administrator password of the lab installation
# Each run makes two failed logins on purpose (5 in a short time lock the login).
import socket, sys, threading
from playwright.sync_api import sync_playwright
NAME, PORT, PASSWORD = sys.argv[1], int(sys.argv[2]), sys.argv[3]

def forward(local_port, target_port):
    """Stand-in for an SSH tunnel: local_port -> 127.0.0.1:target_port."""
    def pipe(a, b):
        try:
            while (d := a.recv(65536)): b.sendall(d)
        except OSError: pass
        finally:
            for s in (a, b):
                try: s.shutdown(socket.SHUT_RDWR)
                except OSError: pass
    srv = socket.socket(); srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    srv.bind(("127.0.0.1", local_port)); srv.listen(50)
    def loop():
        while True:
            c, _ = srv.accept(); u = socket.create_connection(("127.0.0.1", target_port))
            threading.Thread(target=pipe, args=(c, u), daemon=True).start()
            threading.Thread(target=pipe, args=(u, c), daemon=True).start()
    threading.Thread(target=loop, daemon=True).start()
forward(9090, PORT)
ok = fail = 0
def check(label, cond, detail=""):
    global ok, fail
    if cond: ok += 1; print("ok   ", label)
    else: fail += 1; print("FAIL ", label, detail)
def run(p, name, base, extra_args=()):
    print("==", name, base)
    b = p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--no-sandbox", "--no-proxy-server", *extra_args])
    ctx = b.new_context(ignore_https_errors=True); page = ctx.new_page()
    errors = []; page.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    page.goto(base + "/admin/"); check("sans session : renvoyé vers la page de connexion", page.url.endswith("/admin/login"), page.url)
    page.fill("input[type=password]", "mauvais-mot-de-passe"); page.click("button[type=submit], input[type=submit]"); page.wait_for_load_state()
    check("mauvais mot de passe : refusé, pas de session", "/admin/login" in page.url and not [c for c in ctx.cookies() if c["value"]], page.url)
    errors.clear()   # the 401 of the wrong password above is expected
    page.goto(base + "/admin/login")
    page.fill("input[type=password]", PASSWORD); page.click("button[type=submit], input[type=submit]"); page.wait_for_load_state()
    check("bon mot de passe : tableau de bord", page.url.rstrip("/").endswith("/admin"), page.url)
    cookies = [c for c in ctx.cookies() if c["path"] == "/admin"]
    check("cookie de session gardé par le navigateur", len(cookies) == 1, str(ctx.cookies()))
    if cookies:
        c = cookies[0]; check("cookie marqué Secure, HttpOnly, SameSite=Strict", c["secure"] and c["httpOnly"] and c["sameSite"] == "Strict", str(c))
    page.reload(); page.wait_for_load_state()
    check("rechargement : la session tient", "/admin/login" not in page.url, page.url)
    title = page.title(); links = page.locator("a").all_inner_texts()
    print("      titre :", title, "| liens :", ", ".join(t.strip() for t in links if t.strip())[:160])
    target = next((t for t in links if "Ajouter une monnaie" in t), None)
    if target:
        page.click("text=" + target.strip()); page.wait_for_load_state()
        check("page « Ajouter une monnaie » ouverte avec la session", "/admin/login" not in page.url and page.locator("form").count() > 0, page.url)
    check("aucune erreur dans la console du navigateur", not errors, "; ".join(errors)[:200])
    ctx.clear_cookies(); page.goto(base + "/admin/")
    check("session effacée : de nouveau la page de connexion", page.url.endswith("/admin/login"), page.url)
    b.close()
with sync_playwright() as p:
    run(p, "A. port local transféré (comme un tunnel SSH)", "http://localhost:9090")
    run(p, "B. à travers Caddy, en HTTPS", "https://" + NAME, ["--host-resolver-rules=MAP %s 127.0.0.1" % NAME])
print("\n%d réussis, %d en échec" % (ok, fail)); sys.exit(1 if fail else 0)
