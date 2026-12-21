"""Headless-browser check of the "API" page of the public site and of the public API read
from a page of another site.

Usage: ui_api_check.py BASE_URL SHOTS_DIR OTHER_ORIGIN
BASE_URL is the site as nginx serves it (for instance http://127.0.0.1:8080), with
xtrapool-api answering /api/v1/. OTHER_ORIGIN is any other web address that serves a page
(for instance http://localhost:8099, started with "python3 -m http.server 8099"): the
browser is sent there, and asks the pool's routes from that page.
"""
import json, sys, urllib.request
from playwright.sync_api import sync_playwright

BASE, SHOTS, OTHER = sys.argv[1].rstrip("/"), sys.argv[2], sys.argv[3].rstrip("/")
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
get = lambda path: json.load(opener.open(BASE + path))
results, errors = [], []

def check(name, cond, detail=""):
    results.append((name, bool(cond), str(detail)))

with sync_playwright() as p:
    b = p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--no-sandbox", "--no-proxy-server"])
    ctx = b.new_context(viewport={"width": 1180, "height": 900})
    pg = ctx.new_page()
    pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    pg.on("pageerror", lambda e: errors.append(str(e)))

    listed = get("/api/v1/pools")
    ids = [c["id"] for c in listed["coins"]]
    check("the API lists at least one coin", len(ids) >= 1, ids)

    # ---- the page
    pg.goto(BASE + "/#api"); pg.reload(); pg.wait_for_timeout(1500)
    t = pg.inner_text("main")
    check("page: title", pg.inner_text("main h1") == "Public API")
    check("page: the API link of the menu is the current one",
          pg.locator("nav a[aria-current=page]").all_inner_texts() == ["API"])
    check("page: says read-only, GET only, 429, open to other sites",
          "Read-only" in t and "GET" in t and "429" in t and "Access-Control-Allow-Origin: *" in t)
    check("page: addresses written with this site's own address",
          "GET %s/api/v1/pools" % BASE in t and "GET %s/api/v1/pool/%s" % (BASE, ids[0]) in t, t[:300])
    links = pg.locator("main a[href^='/api/v1/pool/']")
    check("page: one link per coin the API lists now", [a.get_attribute("href") for a in links.all()] == ["/api/v1/pool/" + i for i in ids])
    check("page: the fields of a coin's document are described",
          pg.locator("main table tbody tr").count() >= 12 and "pool.hashrate" in t and "network.height" in t and "modes[]" in t)
    mode = next((m["id"] for c in ids for m in get("/api/v1/pool/" + c).get("modes", [])), None)
    check("page: the routes of one miner use a real pool id", mode is not None and "GET %s/api/pools/%s/miners/ADDRESS" % (BASE, mode) in t, mode)
    check("page: fits 1180 px without scrolling sideways", pg.evaluate("document.documentElement.scrollWidth <= window.innerWidth"))
    inner = pg.evaluate("(() => { const s = document.querySelector('main .scroll'); return [s.scrollWidth, s.clientWidth]; })()")
    check("page: the table of fields shows whole, without a scroll bar of its own", inner[0] <= inner[1], inner)
    pg.screenshot(path=SHOTS + "/api_page.png", full_page=True)
    pg.set_viewport_size({"width": 390, "height": 800}); pg.wait_for_timeout(300)
    check("page: fits a 390 px phone", pg.evaluate("document.documentElement.scrollWidth <= window.innerWidth"),
          pg.evaluate("document.documentElement.scrollWidth"))
    pg.screenshot(path=SHOTS + "/api_page_phone.png", full_page=True)
    pg.set_viewport_size({"width": 1180, "height": 900})

    # A link of the page opens the document itself. Chrome then asks for a favicon the
    # document cannot name: that 404 is not counted.
    site_errors = list(errors)
    pg.goto(BASE + "/api/v1/pool/" + ids[0]); doc = json.loads(pg.inner_text("body"))
    pg.wait_for_timeout(300); del errors[:]
    check("a coin's document opens in the browser", doc["spec"] == "miningboard-pool-v1" and isinstance(doc["pool"]["hashrate"], (int, float)))

    # ---- the other pages still open
    for hash_, word in (("", "Coins"), ("#miner", "My miner"), ("#calculator", "calculator")):
        pg.goto(BASE + "/" + hash_); pg.reload(); pg.wait_for_timeout(1200)
        check("page %r still opens" % (hash_ or "home"), word.lower() in pg.inner_text("body").lower())
    site_errors += errors; del errors[:]

    # ---- from a page of another site
    pg.goto(OTHER + "/"); pg.wait_for_timeout(300)
    read = """async (url) => { try { const r = await fetch(url); return [r.status, (await r.text()).slice(0, 60)]; }
                              catch (e) { return ['blocked', String(e)]; } }"""
    for path, allowed in (("/api/v1/pools", True), ("/api/v1/pool/" + ids[0], True), ("/api/pools", True),
                          ("/site.json", False), ("/", False), ("/external.json", False)):
        status, text = pg.evaluate(read, BASE + path)
        check("other site: %s is %s" % (path, "readable" if allowed else "not readable"),
              (status == 200) if allowed else (status == "blocked"), (status, text))
    status, text = pg.evaluate("""async (url) => { try { const r = await fetch(url, { method: 'POST', body: '{}' }); return [r.status, '']; }
                                                    catch (e) { return ['blocked', String(e)]; } }""", BASE + "/api/v1/pools")
    check("other site: writing is refused", status in (403, "blocked"), status)
    b.close()

failed = [r for r in results if not r[1]]
for name, ok, detail in results:
    print(("ok   " if ok else "FAIL ") + name + ("" if ok else "  -> " + detail[:300]))
print("site console errors: %d" % len(site_errors), site_errors[:3])
print("%d checks, %d failed" % (len(results), len(failed)))
sys.exit(1 if failed or site_errors else 0)
