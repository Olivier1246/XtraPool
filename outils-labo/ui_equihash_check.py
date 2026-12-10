"""Headless-browser check of the public site for an equihash-family coin (Zcash).

Usage: ui_equihash_check.py BASE_URL
Expects the lab pools zec-solo and zec-pplns. No share can exist on the lab (see zec_lab_up.sh),
so only the pages and the unit (Sol/s) are checked.
"""
import sys
from playwright.sync_api import sync_playwright
BASE = sys.argv[1]
HOST = BASE.split("//")[1].split("/")[0]
results, errors = [], []
def check(name, cond, detail=""): results.append((name, bool(cond), detail))
with sync_playwright() as p:
    b = p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--no-sandbox", "--no-proxy-server", f"--host-resolver-rules=MAP {HOST} 127.0.0.1"])
    pg = b.new_context(viewport={"width": 1180, "height": 900}, ignore_https_errors=True).new_page()
    pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    pg.on("pageerror", lambda e: errors.append(str(e)))
    def go(h): pg.goto(BASE + "/" + h); pg.wait_for_timeout(1300); return pg.inner_text("body")
    t = go("")
    card = pg.locator("a,article,section,div").filter(has_text="ZCash").last.inner_text() if "ZCash" in t else ""
    check("home: ZCash card, hashrate in Sol/s", "ZCash" in t and "Equihash" in t and "Sol/s" in t, card[:200])
    check("home: other coins still in H/s", "H/s" in t.replace("Sol/s", ""))
    t = go("#zcash")
    tiles = pg.locator(".tiles .tile").all_inner_texts()
    check("coin page: 8 tiles, pool and network rate in Sol/s", len(tiles) == 8 and sum("Sol/s" in x for x in tiles) == 2, " / ".join(x.replace("\n", " ") for x in tiles)[:400])
    check("coin page: connection box", "stratum+tcp://" in t and ":3192" in t and "VOTRE_ADRESSE_ZEC" in t, t[t.find("Se connecter"):][:300])
    pg.screenshot(path="/tmp/zec-pool.png", full_page=True)
    t = go("#bitcoin")
    check("bitcoin page: no Sol/s", "Sol/s" not in t and "H/s" in t)
    go("#calculateur")
    options = pg.locator("#calc-pool option").all_inner_texts()
    check("calculator: Zcash not offered", options and not any("ZCash" in o for o in options), str(options)[:200])
    b.close()
for name, ok, detail in results: print(("OK   " if ok else "FAIL ") + name + ("" if ok else " :: " + detail))
print("console errors:", errors)
sys.exit(0 if all(r[1] for r in results) and not errors else 1)
