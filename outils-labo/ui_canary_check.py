"""Headless-browser check of the Canary pages of the public site: a pool that runs beside
Miningcore on another machine (xtrapool-canary), declared in external.json and read through
the nginx relays /canary/stats and /canary/miner/.

Usage: ui_canary_check.py BASE_URL SHOTS_DIR MINER_ADDRESS
BASE_URL is the site as nginx serves it (for instance http://127.0.0.1:8080). The lab is the
one of canary_lab_up.sh, after fzy_install_part.sh --canary-upstream and canary_lab_up.sh
relay: a private Canary chain where the pool found blocks and paid MINER_ADDRESS, which has
a computer connected in each mode (canary_lab_up.sh miner 3344 rigA, miner 3345 rigSolo).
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

    declared = get("/external.json")["pools"]
    ext = [e for e in declared if e["id"] == "canary"]
    site = get("/site.json")
    check("external.json lists Canary with both ports", len(ext) == 1 and ext[0]["kind"] == "canary-pool"
          and ext[0]["pplnsPort"] == 3344 and ext[0]["soloPort"] == 3345, ext)
    stats = get("/canary/stats")
    host = site["stratumHost"]
    prefix = {"mainnet": "canary1", "testnet": "tcanary1", "devnet": "dcanary1"}[stats["network"]]

    # ---- home
    t = go("")
    rows = pg.locator("main section").nth(1).locator("tbody tr")
    row = rows.filter(has_text="Canary")
    check("home: one Canary row", row.count() == 1, rows.count())
    rt = row.inner_text() if row.count() == 1 else ""
    check("home: algorithm, both modes and fee", row.locator(".chip").all_inner_texts() == ["Lattice PoW"]
          and "PPLNS · Solo" in rt and "%g%%" % stats["fee_percent"] in rt, rt)
    check("home: rates in tickets per second, never H/s", rt.count("tickets/s") == 2 and "H/s" not in rt, rt)
    miners = sum(m["miners"] for m in stats["modes"].values())
    check("home: miners of the pool", str(miners) in rt.split(), rt)
    latest = pg.locator("main section").nth(2).inner_text()
    check("home: latest blocks include Canary ones with their state", "CANARY" in latest and ("confirmed" in latest or "pending" in latest), latest[:200])
    check("home: one badge and one Mine link per row", pg.locator("main .badge").count() == rows.count() == pg.locator("main td a.btn").count())
    fits = pg.evaluate("(() => { const s = document.querySelector('main section:nth-of-type(2) .scroll'); return [s.scrollWidth, s.clientWidth]; })()")
    check("home: the table fits 1180 px without scrolling", fits[0] <= fits[1] and pg.evaluate("document.documentElement.scrollWidth <= window.innerWidth"), fits)
    pg.screenshot(path=SHOTS + "/canary_home.png", full_page=True)

    # ---- coin page
    t = go("#canary")
    labels = pg.locator(".tiles .tile .label").all_inner_texts()
    check("coin: tiles (pool rate, one per mode, miners, last block, network, height, blocks)",
          labels == ["Pool rate", "PPLNS", "Solo", "Miners online", "Last block found", "Network rate", "Block height", "Blocks found"], labels)
    check("coin: header chips (modes, fee, minimum payout)", pg.locator(".head .chip").all_inner_texts()[:4] == ["CANARY", "Lattice PoW", "PPLNS", "Solo"]
          and "fee %g%%" % stats["fee_percent"] in t and "minimum payout %s CANARY" % amount(stats["min_payout"]) in t, pg.locator(".head .chip").all_inner_texts())
    check("coin: block height", "{:,}".format(stats["network_height"]) in t or str(stats["network_height"]) in t)
    found = stats["blocks_pending"] + stats["blocks_confirmed"]
    check("coin: blocks found", "{:,}".format(found) in pg.locator(".tiles .tile").nth(7).inner_text(), pg.locator(".tiles .tile").nth(7).inner_text())
    for port in (3344, 3345):
        check("coin: command with placeholders, port %d" % port, "canary pool-mine --pool %s:%d --user %sYOUR_ADDRESS.NAME" % (host, port, prefix) in t)
    check("coin: limits (own miner, no TLS, solo and PPLNS, confirmations, network fee)", "canary pool-mine" in t and "No encrypted (TLS) port" in t
          and "Solo: a block goes to the miner who found it" in t and "%d blocks after it was found" % stats["confirmations"] in t
          and "network fee of each payment is taken out" in t)
    check("coin: link to the project's releases", pg.locator("a[href='https://github.com/CrimsonLuckyLabs/Canary-Coin/releases']").count() == 1)
    check("coin: a pool that is not on the main network says so", ("not on the main network" in t) == (stats["network"] != "mainnet"))
    block_rows = pg.locator("main section").nth(2).locator("tbody tr")
    first = block_rows.first.inner_text() if block_rows.count() else ""
    check("coin: recent blocks, one row each, with mode and state", block_rows.count() == min(len(stats["blocks"]), 15) >= 1
          and {"pplns": "PPLNS", "solo": "Solo"}[stats["blocks"][0]["mode"]] in first and stats["blocks"][0]["status"] in first, first)
    pay = pg.locator("main section").nth(3)
    check("coin: recent payments, amount and network fee", pay.locator("tbody tr").count() == min(len(stats["payments"]), 15) >= 1
          and all(amount(x["amount"]) in pay.inner_text() and amount(x["fee"]) in pay.inner_text() for x in stats["payments"][:5]), pay.inner_text()[:300])
    check("coin: no payments-paused banner while payouts are on", ("Payments are paused" in t) == (not stats["payouts"]))
    pg.fill("#connect-address", MINER); pg.fill("#connect-worker", "rig1"); pg.wait_for_timeout(200)
    t2 = pg.inner_text("body")
    check("coin: address and worker go into both commands", all("--pool %s:%d --user %s.rig1" % (host, port, MINER) in t2 for port in (3344, 3345)))
    pg.fill("#connect-worker", "bad name!"); pg.wait_for_timeout(200)
    check("coin: unusable worker name refused", ".NAME" in pg.inner_text("body") and pg.locator(".hint.bad:visible").count() == 1)
    pg.fill("#connect-worker", "rig1")
    pg.screenshot(path=SHOTS + "/canary_coin.png", full_page=True)

    # ---- my miner
    t = go("#miner")
    options = pg.locator("#lookup-pool option").all_inner_texts()
    check("miner: Canary offered beside the Miningcore pools", "Canary — PPLNS · Solo" in options and any("Monero" in o for o in options), options)
    pg.select_option("#lookup-pool", "canary"); pg.wait_for_timeout(300)
    check("miner: address typed on the coin page is proposed", pg.input_value("#lookup-address") == MINER, pg.input_value("#lookup-address")[:40])
    pg.fill("#lookup-address", MINER); pg.click("form.lookup button"); pg.wait_for_timeout(1500)
    t = pg.inner_text("body")
    d = get("/canary/miner/" + MINER)
    check("miner: six tiles", pg.locator(".tiles .tile .label").all_inner_texts()
          == ["Rate", "Computers connected", "Shares", "Balance due", "Waiting for confirmations", "Total paid"], pg.locator(".tiles .tile .label").all_inner_texts())
    check("miner: paid, due and waiting amounts", amount(d["paid"]) + " CANARY" in t and amount(d["pending"]) + " CANARY" in t, {k: d[k] for k in ("paid", "pending", "balance")})
    tables = pg.locator("main .scroll")   # the computers, then the payments: a table, or its "nothing yet" line
    check("miner: one row per computer, with its mode", tables.nth(0).locator("tbody tr").count() == len(d["workers"]) >= 2
          and all(w["worker"] in tables.nth(0).inner_text() for w in d["workers"])
          and "PPLNS" in tables.nth(0).inner_text() and "Solo" in tables.nth(0).inner_text(), tables.nth(0).inner_text())
    check("miner: payments of this address", tables.nth(1).locator("tbody tr").count() == len(d["payments"]) >= 1
          and amount(d["payments"][0]["amount"]) in tables.nth(1).inner_text(), tables.nth(1).inner_text()[:200])
    pg.screenshot(path=SHOTS + "/canary_miner.png", full_page=True)
    pg.fill("#lookup-address", prefix + "q" * 100); pg.click("form.lookup button"); pg.wait_for_timeout(1200)
    check("miner: unknown address", "No known activity for this address" in pg.inner_text("body"))
    for bad in ("<img src=x onerror=alert(1)>", MINER + ".rig1", "FZY" + "0" * 40):
        pg.fill("#lookup-address", bad); pg.click("form.lookup button"); pg.wait_for_timeout(800)
        check("miner: what is not an address is refused, nothing injected (%s)" % bad[:12], "This is not a Canary address" in pg.inner_text("body") and pg.locator("main img").count() == 0)
    pg.select_option("#lookup-pool", "xmr1"); pg.wait_for_timeout(500)
    check("miner: a Miningcore pool still works", "This is not a Canary address" not in pg.inner_text("body"))

    # ---- calculator and phone width
    t = go("#calculator")
    check("calculator: Canary not offered", "Canary" not in " ".join(pg.locator("main select option").all_inner_texts()))
    phone = b.new_context(viewport={"width": 390, "height": 800}).new_page()
    phone.on("pageerror", lambda e: errors.append(str(e)))
    for hash_ in ("", "#canary", "#miner"):
        phone.goto(BASE + "/" + hash_); phone.reload(); phone.wait_for_timeout(1200)
        check("phone (390 px): page %r does not overflow sideways" % hash_, phone.evaluate("document.documentElement.scrollWidth <= window.innerWidth"),
              phone.evaluate("[document.documentElement.scrollWidth, window.innerWidth]"))
    phone.goto(BASE + "/#canary"); phone.reload(); phone.wait_for_timeout(1200)
    phone.screenshot(path=SHOTS + "/canary_phone.png", full_page=True)
    b.close()

check("no console error, no page error", not errors, errors[:5])
bad = [r for r in results if not r[1]]
for name, ok, detail in results:
    print(("ok   " if ok else "FAIL ") + name + ("" if ok else "\n       " + detail[:600]))
print("\n%d checks, %d failed" % (len(results), len(bad)))
sys.exit(1 if bad else 0)
