"""Headless-browser check of the public site while a Shear pool reads its chain again
(its front says "state": "syncing"): the site says "syncing its chain", not "offline".

Usage: ui_shear_sync_check.py BASE_URL SHOTS_DIR
The lab is the one of shear_lab_up.sh; the pool was started and then frozen (kill -STOP) before
it was level with its node, or it is in front of a long chain.
"""
import json, sys, urllib.request
from playwright.sync_api import sync_playwright

BASE, SHOTS = sys.argv[1].rstrip("/"), sys.argv[2]
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
doc = json.load(opener.open(BASE + "/shear/stats"))
results, errors = [], []
def check(name, cond, detail=""):
    results.append((name, bool(cond), str(detail)))

check("the relay of the site gives the front's document, state syncing", doc.get("state") == "syncing" and doc.get("up") is False, doc)
with sync_playwright() as p:
    b = p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--no-sandbox", "--no-proxy-server"])
    for width, name in ((1180, "wide"), (390, "phone")):
        ctx = b.new_context(viewport={"width": width, "height": 900})
        pg = ctx.new_page()
        pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
        pg.on("pageerror", lambda e: errors.append(str(e)))
        pg.goto(BASE + "/"); pg.reload(); pg.wait_for_timeout(1800)
        home = pg.inner_text("body")
        check(f"{name}: home: the Shear row says it is syncing", "syncing its chain" in home, home[:0])
        check(f"{name}: home: the ticker says so, and not offline", "Shear pool: syncing its chain" in home and "Shear pool offline" not in home)
        check(f"{name}: home: no sideways scroll", pg.evaluate("document.documentElement.scrollWidth <= window.innerWidth"))
        pg.screenshot(path=f"{SHOTS}/shear_sync_home_{name}.png")
        pg.goto(BASE + "/#shear"); pg.reload(); pg.wait_for_timeout(1800)
        page = pg.inner_text("body")
        check(f"{name}: coin page: the notice", pg.locator("#shear-syncing").count() == 1 and "gives no work until it is level with its node" in page)
        check(f"{name}: coin page: the miner's command is still there, with the fee", "shear-k --claim-key" in page and "--max-fee 0.5" in page and "fee 0.5%" in page)
        check(f"{name}: coin page: not said unavailable", "statistics of this pool are unavailable" not in page)
        check(f"{name}: coin page: blocks table says syncing", "The pool is syncing its chain." in page)
        check(f"{name}: coin page: no sideways scroll", pg.evaluate("document.documentElement.scrollWidth <= window.innerWidth"))
        pg.screenshot(path=f"{SHOTS}/shear_sync_coin_{name}.png", full_page=True)
        ctx.close()
    b.close()
check("no error in the browser console", not errors, errors[:3])
bad = [r for r in results if not r[1]]
for n, ok, d in results:
    print(("ok   " if ok else "FAIL ") + n + ("" if ok else "  :: " + d[:300]))
print(f"{len(results)} checks, {len(bad)} failed")
sys.exit(1 if bad else 0)
