"""Headless-browser check of the "Difficultés" page of the administration.

Usage: ui_difficulty_check.py BASE_URL        (bench set up by difficulty_bench.sh)
Password in LAB_ADMIN_PASSWORD, directory of the bench in BENCH (default /tmp/xp-bench).
Miningcore is replaced by fake_miningcore.py: what is checked is the page, the files the
service writes and its restart-and-check sequence, not Miningcore's use of the values.
"""
import json, os, sys, urllib.request
from playwright.sync_api import sync_playwright
BASE = sys.argv[1]; B = os.environ.get("BENCH", "/tmp/xp-bench")
results, errors = [], []
def check(name, cond, detail=""): results.append((name, bool(cond), detail))
def pools(): return {p["id"]: p for p in json.load(open(f"{B}/state/pools.json"))["pools"]}
def config(name="config.json"): return {p["id"]: p for p in json.load(open(f"{B}/mc/{name}"))["pools"]}
def port(p): return next(iter(p["ports"].values()))
def diffs(source): return {i: (port(p)["difficulty"], port(p)["varDiff"]["minDiff"]) for i, p in source.items()}
def restarts(): return len(open(f"{B}/restarts.log").read().split()) if os.path.exists(f"{B}/restarts.log") else 0
def served():
    api = json.load(urllib.request.build_opener(urllib.request.ProxyHandler({})).open("http://127.0.0.1:4000/api/pools"))
    return {p["id"]: (port(p)["difficulty"], port(p)["varDiff"]["minDiff"]) for p in api["pools"]}
ONE = {"btc-solo": (1, 1), "btc-pplns": (1, 1), "xmr-solo": (1, 1), "xmr-pplns": (1, 1)}
FIELDS = {"xmr-solo": "xmr-solo_3336", "xmr-pplns": "xmr-pplns_3335", "btc-solo": "btc-solo_3334", "btc-pplns": "btc-pplns_3333"}
with sync_playwright() as p:
    b = p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--no-sandbox", "--no-proxy-server"])
    ctx = b.new_context(viewport={"width": 1180, "height": 900}); pg = ctx.new_page()
    # A refused form is answered with status 400, a change undone with 409: Chrome reports
    # both as a resource that failed to load. Any other console error counts.
    expected = ("the server responded with a status of 400", "the server responded with a status of 409")
    pg.on("console", lambda m: errors.append(m.text) if m.type == "error" and not any(e in m.text for e in expected) else None)
    pg.on("pageerror", lambda e: errors.append(str(e)))
    def form(coin): return pg.locator("form.node", has=pg.locator(f"input[name=coin][value={coin}]"))
    def fill(coin, values):
        pg.goto(BASE + "/admin/coins/difficulty"); pg.wait_for_timeout(300)
        for pool, (start, floor) in values.items():
            pg.fill(f"input[name='diff_{FIELDS[pool]}']", start); pg.fill(f"input[name='mindiff_{FIELDS[pool]}']", floor)
        form(coin).get_by_role("button", name="Vérifier et appliquer").click(); pg.wait_for_timeout(400)
        return pg.inner_text("body")
    def post(data, token=None):
        # A form the browser would not send (empty required field, unknown coin, bad token).
        pg.goto(BASE + "/admin/coins/difficulty"); csrf = pg.input_value("input[name=csrf] >> nth=0")
        r = ctx.request.post(BASE + "/admin/coins/difficulty", form={"csrf": token or csrf, **data}, max_redirects=0)
        return r.status, r.text()
    XMR = {"coin": "monero", "diff_xmr-solo_3336": "1", "mindiff_xmr-solo_3336": "1", "diff_xmr-pplns_3335": "1", "mindiff_xmr-pplns_3335": "1"}

    pg.goto(BASE + "/admin/login"); pg.fill("input[name=password]", os.environ["LAB_ADMIN_PASSWORD"]); pg.click("button[type=submit]"); pg.wait_for_timeout(600)
    check("dashboard: link to the page", pg.get_by_role("link", name="Difficultés").count() == 1)
    # First apply of the bench: Miningcore gets its configuration and starts.
    pg.get_by_role("button", name="Vérifier les changements").click(); pg.wait_for_timeout(300)
    pg.get_by_role("button", name="Appliquer").click(); pg.wait_for_timeout(1500)
    check("bench: the four pools are served with every difficulty at 1", served() == ONE, str(served()))
    r0 = restarts()

    pg.goto(BASE + "/admin/"); pg.get_by_role("link", name="Difficultés").click(); pg.wait_for_timeout(400); t = pg.inner_text("body")
    check("page: one form per added coin, one block per port", pg.locator("form.node").count() == 2 and pg.locator("fieldset").count() == 4
          and all(x in t for x in ["Bitcoin", "Monero", "Pool xmr-pplns — port 3335", "Pool xmr-solo — port 3336", "Pool btc-pplns — port 3333", "Pool btc-solo — port 3334"]))
    check("page: values in place shown as typed", all(pg.input_value(f"input[name='{k}_{f}']") == "1" for f in FIELDS.values() for k in ("diff", "mindiff")))
    check("page: warning about the restart, Monero rule", "déconnecte tous les mineurs" in t and "nombres entiers, de 1 à 42\u202f524\u202f428" in t and "25\u202f000 (10\u202f000)" in t and "Une difficulté de 1 vaut un seul hachage" in t)
    pg.screenshot(path="/tmp/difficulty-1.png", full_page=True)

    t = fill("monero", {})
    check("same values: nothing changed, no restart", "Aucun changement" in t and restarts() == r0 and diffs(pools()) == ONE)

    refused = [
        ("fraction", {"xmr-pplns": ("25000.5", "1000")}, "nombres entiers de 1 à 42 524 428"),
        ("above the maximum", {"xmr-pplns": ("42524429", "1000")}, "nombres entiers de 1 à 42 524 428"),
        ("floor above the start", {"xmr-solo": ("1000", "25000")}, "la minimale au plus égale à celle de départ"),
        ("zero", {"xmr-solo": ("0", "0")}, "doivent être positives"),
        ("not a number", {"xmr-solo": ("beaucoup", "1")}, "nombre attendu"),
    ]
    for name, values, message in refused:
        t = fill("monero", values)
        check(f"refused: {name}", "Difficultés refusées" in t and message in t and "Rien n'a été changé" in t and restarts() == r0 and diffs(pools()) == ONE, t[:200])
    for name, data, token, want in [
        ("empty field", {**XMR, "mindiff_xmr-solo_3336": ""}, None, 400),
        ("field left out", {k: v for k, v in XMR.items() if k != "diff_xmr-pplns_3335"}, None, 400),
        ("coin not added from the page", {**XMR, "coin": "litecoin"}, None, 400),
        ("no coin", {k: v for k, v in XMR.items() if k != "coin"}, None, 400),
        ("wrong token", {**XMR, "diff_xmr-solo_3336": "25000"}, "0" * 64, 403),
    ]:
        status, _ = post(data, token)
        check(f"refused: {name}", status == want and restarts() == r0 and diffs(pools()) == ONE, str(status))
    anonymous = b.new_context().request.post(BASE + "/admin/coins/difficulty", form={**XMR, "diff_xmr-solo_3336": "25000"}, max_redirects=0)
    check("refused: no session", anonymous.status == 303 and anonymous.headers.get("location") == "/admin/login" and diffs(pools()) == ONE, str(anonymous.status))
    check("no session: the page itself asks to log in", b.new_context().request.get(BASE + "/admin/coins/difficulty", max_redirects=0).status == 303)

    before = json.load(open(f"{B}/state/pools.json"))
    t = fill("monero", {"xmr-solo": ("25000", "1000"), "xmr-pplns": ("25 000".replace(" ", ""), "1000")})
    WANT = {**ONE, "xmr-solo": (25000, 1000), "xmr-pplns": (25000, 1000)}
    check("applied: outcome page lists what changed", "Changements appliqués" in t and "Pool xmr-solo, port 3336 : départ 1 → 25000, minimale 1 → 1000." in t
          and "Pool xmr-pplns, port 3335 : départ 1 → 25000, minimale 1 → 1000." in t and "4 pool(s) servie(s), 4 port(s) de minage ouvert(s)" in t, t[:400])
    check("applied: one restart, new values saved, written for Miningcore and served", restarts() == r0 + 1 and diffs(pools()) == WANT and diffs(config()) == WANT and served() == WANT, str(served()))
    check("applied: previous configuration kept beside the new one", diffs(config("config.json.previous")) == ONE)
    after = json.load(open(f"{B}/state/pools.json"))
    for pool in after["pools"][2:]:
        port(pool)["difficulty"] = 1.0; port(pool)["varDiff"]["minDiff"] = 1.0
    check("applied: nothing else of the saved pools changed", after == before)
    pg.screenshot(path="/tmp/difficulty-2.png", full_page=True)
    pg.goto(BASE + "/admin/coins/difficulty"); pg.wait_for_timeout(300)
    check("applied: the page shows the new values", pg.input_value("input[name='diff_xmr-pplns_3335']") == "25000" and pg.input_value("input[name='mindiff_xmr-pplns_3335']") == "1000"
          and pg.input_value("input[name='diff_btc-pplns_3333']") == "1")
    pg.goto(BASE + "/admin/"); pg.wait_for_timeout(300)
    check("applied: the dashboard finds Miningcore's file in step with the saved state", "ne correspond pas" not in pg.inner_text("body"))

    r1 = restarts()
    t = fill("monero", {"xmr-pplns": ("666", "1")})
    check("Miningcore does not come back: way back announced", "Échec : retour à l'état précédent" in t and "Difficultés précédentes rétablies." in t and "Miningcore est revenu à l'état précédent" in t, t[:500])
    check("way back: two restarts, previous values saved, written and served again", restarts() == r1 + 2 and diffs(pools()) == WANT and diffs(config()) == WANT and served() == WANT, str(served()))

    r2 = restarts()
    t = fill("bitcoin", {"btc-pplns": ("0,5", "0.25")})
    WANT["btc-pplns"] = (0.5, 0.25)
    check("Bitcoin family: fractions accepted, comma read as a decimal point", "Changements appliqués" in t and "Pool btc-pplns, port 3333 : départ 1 → 0.5, minimale 1 → 0.25." in t
          and restarts() == r2 + 1 and diffs(pools()) == WANT and served() == WANT, t[:300])

    # A coin switched off on the dashboard keeps its form. Its pools stay declared while
    # they pay what they owe, without mining port: the new values wait for its return.
    pg.goto(BASE + "/admin/"); pg.uncheck("input[name=coin_monero]"); pg.get_by_role("button", name="Vérifier les changements").click(); pg.wait_for_timeout(300)
    pg.get_by_role("button", name="Appliquer").click(); pg.wait_for_timeout(1500)
    r3 = restarts()
    t = fill("monero", {"xmr-solo": ("200000", "100000")})
    WANT["xmr-solo"] = (200000, 100000)
    def closed(number):
        import socket
        s = socket.socket(); s.settimeout(1); refused = s.connect_ex(("127.0.0.1", number)) != 0; s.close(); return refused
    check("coin switched off: values saved and written, its mining ports stay closed", "Changements appliqués" in t and "2 port(s) de minage ouvert(s)" in t
          and diffs(pools()) == WANT and diffs(config()) == WANT and restarts() == r3 + 1 and closed(3335) and closed(3336) and not closed(3333), t[:300])
    check("no console error", not errors, "; ".join(errors[:3]))
    b.close()
failed = [r for r in results if not r[1]]
for name, ok, detail in results: print(("ok   " if ok else "FAIL ") + name + ("" if ok else f"  [{detail}]"))
print(f"{len(results) - len(failed)}/{len(results)} checks passed")
sys.exit(1 if failed else 0)
