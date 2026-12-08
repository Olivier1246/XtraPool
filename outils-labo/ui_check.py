"""Headless-browser check of the public site against the running lab."""
import sys
from playwright.sync_api import sync_playwright

# The "miner page" check needs recent shares from LM1.rig1 (mined in the last few minutes):
# the API stops listing a rig once its statistics have aged out.
BASE = sys.argv[1]
PHASE = sys.argv[2]
env = dict(l.strip().split("=", 1) for l in open("/home/claude/pool/addrs.all.env"))
results, errors = [], []

def check(name, cond):
    results.append((name, bool(cond)))

with sync_playwright() as p:
    b = p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--no-sandbox"])
    pg = b.new_page(viewport={"width": 1180, "height": 900}, ignore_https_errors=BASE.startswith("https"))
    pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    pg.on("pageerror", lambda e: errors.append(str(e)))
    def go(hash_):
        pg.goto(BASE + "/" + hash_); pg.wait_for_timeout(900); return pg.inner_text("body")

    if PHASE == "all-on":
        t = go("")
        check("brand is XtraPool", pg.inner_text("#brand") == "XtraPool" and pg.title() == "XtraPool")
        check("3 coin cards", pg.locator(".card").count() == 3)
        check("home lists recent blocks", pg.locator("table tbody tr").count() >= 5)
        check("dogecoin card says mined with Litecoin", "minée avec Litecoin" in t)
        pg.screenshot(path="/tmp/ui-home.png", full_page=True)
        t = go("#litecoin")
        check("ltc solo address", "stratum+tcp://xtrapool.example:3052" in t)
        check("ltc merged password", "doge=VOTRE_ADRESSE_DOGE" in t)
        pg.get_by_role("tab", name="PPLNS").click(); pg.wait_for_timeout(700); t = pg.inner_text("body")
        check("ltc pplns address after tab", "stratum+tcp://xtrapool.example:3062" in t and ":3052" not in t)
        check("ltc pplns payments listed", "Derniers paiements" in t and pg.locator("table").count() == 2)
        pg.screenshot(path="/tmp/ui-coin.png", full_page=True)
        t = go("#dogecoin")
        check("doge explains merged mining", "se mine en même temps que Litecoin" in t and "stratum+tcp" not in t)
        t = go("#bitcoin")
        check("btc solo direct", "Solo direct" in t and "dans le bloc" in t and ":3032" in t and "Derniers paiements" not in t)
        t = go("#mineur")
        pg.select_option("#lookup-pool", "ltc-pplns"); pg.wait_for_timeout(500)
        pg.fill("#lookup-address", env["LM1"]); pg.click("form.lookup button"); pg.wait_for_timeout(900); t = pg.inner_text("body")
        check("miner page shows paid total", "TOTAL PAYÉ" in t.upper() and "LTC" in t and "rig1" in t)
        pg.screenshot(path="/tmp/ui-miner.png", full_page=True)
        pg.fill("#lookup-address", "<img src=x onerror=alert(1)>"); pg.click("form.lookup button"); pg.wait_for_timeout(900); t = pg.inner_text("body")
        check("unknown address handled, no HTML injected", "Aucune activité connue pour cette adresse" in t and pg.locator("main img").count() == 0)
        t = go("#inconnue")
        check("unknown coin handled", "Monnaie indisponible" in t)
        pg.set_viewport_size({"width": 390, "height": 800}); go("#litecoin")
        check("no sideways scroll on a phone", pg.evaluate("document.documentElement.scrollWidth <= window.innerWidth"))
        pg.screenshot(path="/tmp/ui-phone.png", full_page=False)
    else:
        t = go("")
        check("2 coin cards when Dogecoin is unticked", pg.locator(".card").count() == 2 and "Dogecoin" not in pg.inner_text(".cards"))
        t = go("#dogecoin")
        check("hidden coin page says unavailable", "Monnaie indisponible" in t)
        t = go("#litecoin")
        check("ltc password back to x", "doge=" not in t and "stratum+tcp://xtrapool.example:3052" in t)
        t = go("#mineur")
        opts = pg.locator("#lookup-pool option").all_inner_texts()
        check("draining coin still in miner lookup", any("Dogecoin" in o and "paiements en cours" in o for o in opts))
        pg.select_option("#lookup-pool", "doge-pplns"); pg.wait_for_timeout(500)
        pg.fill("#lookup-address", env["DM1"]); pg.click("form.lookup button"); pg.wait_for_timeout(900); t = pg.inner_text("body")
        check("miner can still see Dogecoin payouts", "DOGE" in t and "PAIEMENTS REÇUS" in t.upper())
    b.close()

for name, ok in results:
    print(("OK   " if ok else "FAIL ") + name)
print("console errors:", errors[:6])
sys.exit(0 if all(ok for _, ok in results) and not errors else 1)
