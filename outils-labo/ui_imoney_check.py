"""Headless-browser check of the Internet Money pages of the public site: a pool that runs
beside Miningcore on another machine (the project's imoney-stratum beside its node, read
through xtrapool-imoney-front), declared in external.json and read through the nginx relays
/imoney/stats and /imoney/miner/.

Usage: ui_imoney_check.py BASE_URL SHOTS_DIR MINER_ADDRESS
BASE_URL is the site as nginx serves it (for instance http://127.0.0.1:8080). The lab is the
one of imoney_lab_up.sh, after api_install_part.sh --imoney-upstream and imoney_lab_up.sh
relay: a private chain where the pool was paid blocks, MINER_ADDRESS mines on the shared
port (imoney_lab_up.sh miner ADDRESS rigA), and the pool has made at least one payment.
"""
import json, sys, urllib.request
from playwright.sync_api import sync_playwright

BASE, SHOTS, MINER = sys.argv[1].rstrip("/"), sys.argv[2], sys.argv[3]
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
get = lambda path: json.load(opener.open(BASE + path))
results, errors = [], []

def check(name, cond, detail=""):
    results.append((name, bool(cond), str(detail)))

def amount(text):
    """The site's way of writing an amount: at most 8 decimals, thousands separated."""
    text = ("%.8f" % float(text)).rstrip("0").rstrip(".")
    whole, _, frac = text.partition(".")
    return "{:,}".format(int(whole)) + ("." + frac if frac else "")

with sync_playwright() as p:
    b = p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--no-sandbox", "--no-proxy-server"])
    ctx = b.new_context(viewport={"width": 1180, "height": 900})
    pg = ctx.new_page()
    pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    pg.on("pageerror", lambda e: errors.append(str(e)))
    def go(hash_):
        pg.goto(BASE + "/" + hash_); pg.reload(); pg.wait_for_timeout(1500); return pg.inner_text("body")

    ext = [e for e in get("/external.json")["pools"] if e["id"] == "imoney"]
    site = get("/site.json")
    check("external.json lists Internet Money with its two ports", len(ext) == 1 and ext[0]["kind"] == "imoney-pool"
          and ext[0]["port"] == ext[0]["pplnsPort"] == 3351 and ext[0]["soloPort"] == 3352, ext)
    stats = get("/imoney/stats")
    host = site["stratumHost"]
    test = stats["network"] in ("testnet", "devnet")
    prefix = "imntest:" if test else "imn:"

    # ---- home
    t = go("")
    rows = pg.locator("main section").nth(1).locator("tbody tr")
    row = rows.filter(has_text="Internet Money")
    check("home: one Internet Money row", row.count() == 1, rows.count())
    rt = row.inner_text() if row.count() == 1 else ""
    check("home: algorithm, modes and fee", "Hallmark (FishHash)" in rt and "PPLNS" in rt and "Solo" in rt and "%g%%" % stats["fee_percent"] in rt, rt)
    check("home: rates in hashes per second", "H/s" in rt and "tickets" not in rt, rt)
    check("home: one badge and one Mine link per row", pg.locator("main .badge").count() == rows.count() == pg.locator("main td a.btn").count())
    pg.screenshot(path=SHOTS + "/imoney_home.png", full_page=True)

    # ---- coin page
    t = go("#imoney")
    labels = pg.locator(".tiles .tile .label").all_inner_texts()
    check("coin: tiles", labels == ["Pool hashrate", "Miners online", "Last block paid", "Network hashrate", "Block height", "Blocks found"], labels)
    chips = pg.locator(".head .chip").all_inner_texts()
    check("coin: header chips", chips[:4] == ["IMN", "Hallmark (FishHash)", "PPLNS", "Solo"] and "minimum payout %s IMN" % amount(stats["min_payout"]) in chips
          and "fee %g%% (solo: 0%%)" % stats["fee_percent"] in chips and ("test network" in chips) == test, chips)
    check("coin: a pool on a test network says its coins have no value", ("the coins mined here have no value" in t) == test)
    check("coin: one command per port, with placeholders", all("imoney-gpu-miner --stratum %s:%d --address %sYOUR_ADDRESS" % (host, port, prefix) in t for port in (3351, 3352)),
          t[t.find("imoney-gpu-miner --stratum"):][:240])
    check("coin: limits (project's miner only, graphics card, no TLS, solo without fee nor figures, red blocks, credit, payments)",
          "imoney-gpu-miner" in t and "graphics card of 6 GB or more" in t and "No encrypted (TLS) port" in t
          and "the pool holds nothing, takes no fee and shows no figure for that port" in t and 'merges as "red" pays nothing' in t
          and "A block is credited when its reward is %d blocks deep" % stats["confirmations"] in t
          and "Payments are automatic, once %s IMN are due. The network fee of a payment is paid by the pool." % amount(stats["min_payout"]) in t,
          t[t.find("Payments are automatic"):][:200])
    check("coin: amounts paid and due", " IMN paid so far" in t and " IMN due to miners" in t)
    check("coin: link to the project's releases and to its page", pg.locator("a[href='https://gitlab.com/internet-money-network/imoney/-/releases']").count() == 1
          and pg.locator("a[href='https://internetmoneynetwork.org/']").count() >= 1)
    block_rows = pg.locator("main section").nth(2).locator("tbody tr")
    check("coin: recent blocks, one row each", block_rows.count() == min(len(stats["blocks"]), 15) >= 1, block_rows.count())
    pay = pg.locator("main section").nth(3)
    check("coin: recent payments, one row each", pay.locator("tbody tr").count() == min(len(stats["payments"]), 15) >= 1, pay.inner_text()[:200])
    check("coin: the banner of work follows the pool", ("may hand out no work for now" in t) == bool(stats["paused"]))
    pg.fill("#connect-address", MINER.upper().replace("IMNTEST:", "imntest:").replace("IMN:", "imn:")); pg.fill("#connect-worker", "rig1"); pg.wait_for_timeout(200)
    t2 = pg.inner_text("body")
    check("coin: address (put back in lower case) and worker go into the command",
          all("imoney-gpu-miner --stratum %s:%d --address %s.rig1" % (host, port, MINER) in t2 for port in (3351, 3352)), t2[t2.find("imoney-gpu-miner --stratum"):][:200])
    pg.fill("#connect-worker", "bad name!"); pg.wait_for_timeout(200)
    check("coin: unusable worker name refused", pg.locator(".hint.bad:visible").count() == 1)
    pg.fill("#connect-worker", "rig1"); pg.fill("#connect-address", MINER)
    check("coin: the page fits 1180 px without scrolling sideways", pg.evaluate("document.documentElement.scrollWidth <= window.innerWidth"))
    pg.screenshot(path=SHOTS + "/imoney_coin.png", full_page=True)

    # ---- my miner
    t = go("#miner")
    options = pg.locator("#lookup-pool option").all_inner_texts()
    check("miner: Internet Money offered beside the Miningcore pools", any(o.startswith("Internet Money") for o in options) and any("Monero" in o for o in options), options)
    pg.select_option("#lookup-pool", "imoney"); pg.wait_for_timeout(300)
    pg.fill("#lookup-address", MINER + ".rigA"); pg.click("form.lookup button"); pg.wait_for_timeout(1500)
    t = pg.inner_text("body")
    d = get("/imoney/miner/" + MINER)
    labels = pg.locator(".tiles .tile .label").all_inner_texts()
    check("miner: four tiles, the name of the computer typed with the address is set aside", labels == ["Hashrate", "Balance due", "Being paid", "Total paid"], labels)
    check("miner: total paid", amount(d["paid"]) + " IMN" in t, d["paid"])
    check("miner: one row per payment", pg.locator("main .scroll").first.locator("tbody tr").count() == len(d["payments"]) >= 1, len(d["payments"]))
    check("miner: says what the project's pool does not keep", "keeps no list of computers and no count of shares" in t)
    check("miner: test network said", ("these coins have no value" in t) == test)
    pg.screenshot(path=SHOTS + "/imoney_miner.png", full_page=True)
    pg.fill("#lookup-address", MINER[:-1] + ("0" if MINER[-1] != "0" else "2")); pg.click("form.lookup button"); pg.wait_for_timeout(1200)
    check("miner: an address with a wrong character is refused by the pool, and said", "does not take this for" in pg.inner_text("body"), pg.inner_text("main")[-300:])
    pg.fill("#lookup-address", "0xabc"); pg.click("form.lookup button"); pg.wait_for_timeout(800)
    check("miner: what is not an IMN address is refused before any request", "This is not a Internet Money address" in pg.inner_text("body") or "This is not an Internet Money address" in pg.inner_text("body"))

    # ---- narrow screen
    ctx2 = b.new_context(viewport={"width": 390, "height": 800})
    pn = ctx2.new_page()
    pn.on("pageerror", lambda e: errors.append(str(e)))
    pn.goto(BASE + "/#imoney"); pn.reload(); pn.wait_for_timeout(1500)
    check("phone: the coin page does not scroll sideways", pn.evaluate("document.documentElement.scrollWidth <= window.innerWidth"))
    pn.screenshot(path=SHOTS + "/imoney_coin_390.png", full_page=True)
    b.close()

# The one expected line: the browser's own note of the pool's refusal (400) of the address with a wrong character.
errors = [e for e in errors if "status of 400" not in e]
check("no error in the browser console", not errors, errors[:3])
bad = [r for r in results if not r[1]]
for name, ok, detail in results:
    print(("ok   " if ok else "FAIL ") + name + ("" if ok else "  -> " + detail[:300]))
print("%d checks, %d failed" % (len(results), len(bad)))
sys.exit(1 if bad else 0)
