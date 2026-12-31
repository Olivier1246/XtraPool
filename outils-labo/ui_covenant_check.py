"""Headless-browser check of the Covenant Standard pages of the public site: a pool that runs
beside Miningcore on another machine (xtrapool-covenant, beside the CVN node), declared in external.json and read through the nginx relays
/covenant/stats and /covenant/miner/.

Usage: ui_covenant_check.py BASE_URL SHOTS_DIR MINER_ADDRESS
BASE_URL is the site as nginx serves it (for instance http://127.0.0.1:8080). The lab is the
one of covenant_lab_up.sh, after api_install_part.sh --covenant-upstream and
covenant_lab_up.sh relay: a private CVN chain where the pool found blocks, and MINER_ADDRESS
has at least one computer connected (covenant_lab_up.sh miner ADDRESS rigA), another
address mines solo, and the pool has made at least one payment.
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

    ext = [e for e in get("/external.json")["pools"] if e["id"] == "covenant"]
    site = get("/site.json")
    check("external.json lists Covenant Standard with its two ports", len(ext) == 1 and ext[0]["kind"] == "covenant-pool"
          and ext[0]["port"] == ext[0]["pplnsPort"] == 3347 and ext[0]["soloPort"] == 3348, ext)
    stats = get("/covenant/stats")
    host = site["stratumHost"]
    test = "testnet" in stats["network"] or stats["network"] == "devnet"

    # ---- home
    t = go("")
    rows = pg.locator("main section").nth(1).locator("tbody tr")
    row = rows.filter(has_text="Covenant Standard")
    check("home: one Covenant Standard row", row.count() == 1, rows.count())
    rt = row.inner_text() if row.count() == 1 else ""
    check("home: algorithm, mode and fee", "RandomX (CVN)" in rt and "PPLNS" in rt and "Solo" in rt and "%g%%" % stats["fee_percent"] in rt, rt)
    check("home: rates in hashes per second", "H/s" in rt and "tickets" not in rt, rt)
    latest = pg.locator("main section").nth(2).inner_text()
    check("home: latest blocks include CVN ones", "CVN" in latest, latest[:200])
    check("home: one badge and one Mine link per row", pg.locator("main .badge").count() == rows.count() == pg.locator("main td a.btn").count())
    pg.screenshot(path=SHOTS + "/covenant_home.png", full_page=True)

    # ---- coin page
    t = go("#covenant")
    labels = pg.locator(".tiles .tile .label").all_inner_texts()
    check("coin: tiles", labels == ["Pool hashrate", "PPLNS", "Solo", "Miners online", "Last block found", "Network hashrate", "Block height",
                                    "Blocks found"], labels)
    chips = pg.locator(".head .chip").all_inner_texts()
    check("coin: header chips", chips[:4] == ["CVN", "RandomX (CVN)", "PPLNS", "Solo"] and "minimum payout %s CVN" % amount(stats["min_payout"]) in chips and "fee %g%%" % stats["fee_percent"] in chips
          and ("test network" in chips) == test, chips)
    check("coin: a pool on a test network says its coins have no value", ("the coins mined here have no value" in t) == test)
    check("coin: block height", "{:,}".format(stats["network_height"]) in t or str(stats["network_height"]) in t)
    check("coin: one command per mode, with placeholders", all("xmrig -o %s:%d -u CVN_YOUR_ADDRESS -a rx/0 --keepalive" % (host, port) in t for port in (3347, 3348)),
          t[t.find("xmrig -o"):][:240])
    every = stats["payout_interval"]
    said = "every hour" if every == 3600 else "every %d hours" % (every // 3600) if every % 3600 == 0 else "every minute" if round(every / 60) <= 1 else "every %d minutes" % round(every / 60)
    check("coin: limits (CVN edition only, no TLS, the two modes, confirmations, payments and their fee)", 'XMRig "CVN edition"' in t
          and "No encrypted (TLS) port" in t and "Solo: a block goes to the miner who found it, less the pool fee" in t
          and "A block is credited %d blocks after it was found" % stats["confirmations"] in t
          and "Payments are automatic, %s, once %s CVN are due" % (said, amount(stats["min_payout"])) in t
          and "(%s CVN) is shared between the miners it pays, in proportion" % amount(stats["payment_fee"]) in t, t[t.find("Payments are automatic"):][:260])
    check("coin: amounts paid, due and waiting", amount(stats["paid"]) + " CVN paid so far" in t and amount(stats["owed"]) + " CVN due to miners" in t
          and amount(stats["pending"]) + " CVN waiting for confirmations" in t, {k: stats[k] for k in ("paid", "owed", "pending")})
    check("coin: nothing left of the pool of before", "Paid by the blocks" not in t and "small parts" not in t and "built into" not in t)
    check("coin: link to the project's releases and to its page", pg.locator("a[href='https://github.com/kalashnikovski/cvn_rust/releases']").count() == 1
          and pg.locator("a[href='https://covenantstandard.online/']").count() == 1)
    block_rows = pg.locator("main section").nth(2).locator("tbody tr")
    first = block_rows.first.inner_text() if block_rows.count() else ""
    check("coin: recent blocks, one row each, with mode and state", block_rows.count() == min(len(stats["blocks"]), 15) >= 1 and stats["blocks"][0]["status"] in first
          and {"pplns": "PPLNS", "solo": "Solo"}[stats["blocks"][0]["mode"]] in first, first)
    pay = pg.locator("main section").nth(3)
    check("coin: recent payments, one row each", pay.locator("tbody tr").count() == min(len(stats["payments"]), 15) >= 1
          and amount(stats["payments"][0]["amount"]) + " CVN" in pay.inner_text(), pay.inner_text()[:200])
    check("coin: the banners of payments and of work follow the pool", ("Payments are paused on this pool" in t) == (not stats["payouts"])
          and ("hands out no work for now" in t) == bool(stats["paused"]))
    pg.fill("#connect-address", MINER.lower()); pg.fill("#connect-worker", "rig1"); pg.wait_for_timeout(200)
    t2 = pg.inner_text("body")
    check("coin: address (prefix put back in capitals) and worker go into the command", all("xmrig -o %s:%d -u %s.rig1 -a rx/0 --keepalive" % (host, port, MINER) in t2 for port in (3347, 3348)))
    pg.fill("#connect-worker", "bad name!"); pg.wait_for_timeout(200)
    check("coin: unusable worker name refused", pg.locator(".hint.bad:visible").count() == 1)
    pg.fill("#connect-worker", "rig1"); pg.fill("#connect-address", MINER)
    fits = pg.evaluate("document.documentElement.scrollWidth <= window.innerWidth")
    check("coin: the page fits 1180 px without scrolling sideways", fits)
    pg.screenshot(path=SHOTS + "/covenant_coin.png", full_page=True)

    # ---- my miner
    t = go("#miner")
    options = pg.locator("#lookup-pool option").all_inner_texts()
    check("miner: Covenant Standard offered beside the Miningcore pools", any(o.startswith("Covenant Standard") for o in options) and any("Monero" in o for o in options), options)
    pg.select_option("#lookup-pool", "covenant"); pg.wait_for_timeout(300)
    pg.fill("#lookup-address", MINER); pg.click("form.lookup button"); pg.wait_for_timeout(1500)
    t = pg.inner_text("body")
    d = get("/covenant/miner/" + MINER)
    labels = pg.locator(".tiles .tile .label").all_inner_texts()
    check("miner: six tiles", labels == ["Hashrate", "Computers connected", "Shares", "Balance due", "Waiting for confirmations", "Total paid"], labels)
    check("miner: balance, waiting, paid and network fees", all(amount(d[k]) + " CVN" in t for k in ("balance", "pending", "paid", "fees")),
          {k: d[k] for k in ("balance", "pending", "paid", "fees")})
    tables = pg.locator("main .scroll")
    check("miner: one row per computer", tables.nth(0).locator("tbody tr").count() == len(d["workers"]) >= 1, len(d["workers"]))
    check("miner: names and modes of the computers", all(w["worker"] in tables.nth(0).inner_text() for w in d["workers"])
          and all({"pplns": "PPLNS", "solo": "Solo"}[w["mode"]] in tables.nth(0).inner_text() for w in d["workers"]))
    check("miner: one row per payment", tables.nth(1).locator("tbody tr").count() == len(d["payments"]) >= 1, len(d["payments"]))
    check("miner: test network said", ("these coins have no value" in t) == test)
    pg.screenshot(path=SHOTS + "/covenant_miner.png", full_page=True)
    pg.fill("#lookup-address", "CVN_" + "0" * 48); pg.click("form.lookup button"); pg.wait_for_timeout(1200)
    check("miner: an address the pool has never seen", "No known activity for this address" in pg.inner_text("body"))
    pg.fill("#lookup-address", "0xabc"); pg.click("form.lookup button"); pg.wait_for_timeout(800)
    check("miner: what is not a CVN address is refused before any request", "This is not a Covenant Standard address" in pg.inner_text("body"))

    # ---- narrow screen
    ctx2 = b.new_context(viewport={"width": 390, "height": 800})
    pn = ctx2.new_page()
    pn.on("pageerror", lambda e: errors.append(str(e)))
    pn.goto(BASE + "/#covenant"); pn.reload(); pn.wait_for_timeout(1500)
    check("phone: the coin page does not scroll sideways", pn.evaluate("document.documentElement.scrollWidth <= window.innerWidth"))
    pn.screenshot(path=SHOTS + "/covenant_coin_390.png", full_page=True)
    b.close()

check("no error in the browser console", not errors, errors[:3])
bad = [r for r in results if not r[1]]
for name, ok, detail in results:
    print(("ok   " if ok else "FAIL ") + name + ("" if ok else "  -> " + detail[:300]))
print("%d checks, %d failed" % (len(results), len(bad)))
sys.exit(1 if bad else 0)
