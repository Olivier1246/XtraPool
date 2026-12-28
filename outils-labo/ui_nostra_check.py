"""Headless-browser check of the Nostra pages of the public site: a pool that runs beside
Miningcore on another machine (xtrapool-nostra), declared in external.json and read through
the nginx relays /nostra/stats and /nostra/miner/, with XtraPool's own miner to download.

Usage: ui_nostra_check.py BASE_URL SHOTS_DIR MINER_ADDRESS
BASE_URL is the site as nginx serves it (for instance http://127.0.0.1:8080). The lab is the
one of nostra_lab_up.sh, after fzy_install_part.sh --nostra-upstream and nostra_lab_up.sh
relay: a private Nostra chain where the pool found blocks and paid MINER_ADDRESS, which has
two computers connected (nostra_lab_up.sh miner 3349 rig1 0x…, miner 3349 rig2 0x…).
"""
import io, json, sys, urllib.request, zipfile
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
    ctx = b.new_context(viewport={"width": 1180, "height": 900}, accept_downloads=True)
    pg = ctx.new_page()
    pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    pg.on("pageerror", lambda e: errors.append(str(e)))
    def go(hash_):
        pg.goto(BASE + "/" + hash_); pg.reload(); pg.wait_for_timeout(1500); return pg.inner_text("body")

    declared = get("/external.json")["pools"]
    ext = [e for e in declared if e["id"] == "nostra"]
    site = get("/site.json")
    check("external.json lists Nostra with both ports and the miner to download", len(ext) == 1 and ext[0]["kind"] == "nostra-pool"
          and ext[0]["pplnsPort"] == 3349 and ext[0]["soloPort"] == 3350 and ext[0]["minerDownload"] == "/downloads/xtrapool-nostra-miner.zip", ext)
    stats = get("/nostra/stats")
    host = site["stratumHost"]
    kept = [x for x in stats["payments"] if not x.get("void")]

    # ---- the miner to download
    with opener.open(BASE + "/downloads/xtrapool-nostra-miner.zip") as answer:
        kind, data = answer.headers.get("Content-Type"), answer.read()
    archive = zipfile.ZipFile(io.BytesIO(data))
    names = sorted(archive.namelist())
    check("download: a zip with the miner, two launchers and a notice", kind == "application/zip" and names == sorted(
        "xtrapool-nostra-miner/" + n for n in ("xtrapool-nostra-miner.mjs", "pool-miner.cmd", "pool-miner.sh", "README.txt")), (kind, names))
    launcher = archive.read("xtrapool-nostra-miner/pool-miner.cmd").decode("ascii")
    check("download: the launchers name this site and the pool's own ports", 'set "POOL=%s:3349"' % host in launcher
          and 'POOL="%s:3349"' % host in archive.read("xtrapool-nostra-miner/pool-miner.sh").decode("ascii")
          and "xtrapool.net" not in launcher + archive.read("xtrapool-nostra-miner/README.txt").decode("ascii"), launcher[:400])
    check("download: Windows files end their lines the Windows way", launcher.count("\r\n") == launcher.count("\n") > 10)

    # ---- home
    t = go("")
    rows = pg.locator("main section").nth(1).locator("tbody tr")
    row = rows.filter(has_text="Nostra")
    check("home: one Nostra row", row.count() == 1, rows.count())
    rt = row.inner_text() if row.count() == 1 else ""
    check("home: algorithm, both modes and fee", row.locator(".chip").all_inner_texts() == ["RandomX"]
          and "PPLNS · Solo" in rt and "%g%%" % stats["fee_percent"] in rt, rt)
    check("home: rates in hashes per second", rt.count("H/s") == 2 and "tickets/s" not in rt, rt)
    miners = sum(m["miners"] for m in stats["modes"].values())
    check("home: miners of the pool", str(miners) in rt.split(), rt)
    latest = pg.locator("main section").nth(2).inner_text()
    check("home: latest blocks include Nostra ones with their state", "nostra" in latest and " N\t" in latest and ("confirmed" in latest or "pending" in latest), latest[:200])
    check("home: one badge and one Mine link per row", pg.locator("main .badge").count() == rows.count() == pg.locator("main td a.btn").count())
    fits = pg.evaluate("(() => { const s = document.querySelector('main section:nth-of-type(2) .scroll'); return [s.scrollWidth, s.clientWidth]; })()")
    check("home: the table fits 1180 px without scrolling", fits[0] <= fits[1] and pg.evaluate("document.documentElement.scrollWidth <= window.innerWidth"), fits)
    pg.screenshot(path=SHOTS + "/nostra_home.png", full_page=True)

    # ---- coin page
    t = go("#nostra")
    labels = pg.locator(".tiles .tile .label").all_inner_texts()
    check("coin: tiles (pool hashrate, one per mode, miners, last block, network, height, blocks)",
          labels == ["Pool hashrate", "PPLNS", "Solo", "Miners online", "Last block found", "Network hashrate", "Block height", "Blocks found"], labels)
    chips = pg.locator(".head .chip").all_inner_texts()
    check("coin: header chips (symbol, live proof of work, modes, fee, minimum payout)", chips[:4] == ["N", "RandomX", "PPLNS", "Solo"]
          and "fee %g%%" % stats["fee_percent"] in t and "minimum payout %s N" % amount(stats["min_payout"]) in t, chips)
    check("coin: block height", "{:,}".format(stats["network_height"]) in t or str(stats["network_height"]) in t)
    found = stats["blocks_pending"] + stats["blocks_confirmed"]
    check("coin: blocks found", "{:,}".format(found) in pg.locator(".tiles .tile").nth(7).inner_text(), pg.locator(".tiles .tile").nth(7).inner_text())
    for port in (3349, 3350):
        check("coin: command with a placeholder, port %d" % port, "node xtrapool-nostra-miner.mjs --pool %s:%d --address 0xYOUR_ADDRESS" % (host, port) in t)
    check("coin: the three steps (Node.js, Nostra, the miner of this site)", pg.locator("a[href='https://nodejs.org/']").count() == 1
          and pg.locator("a[href='https://nostra.sh/']").count() == 1
          and pg.locator("a[href='/downloads/xtrapool-nostra-miner.zip'][download]").count() == 1)
    check("coin: limits (own miner, memory, no TLS, solo and PPLNS, confirmations, network fee)", "Only this miner program can mine here" in t and "2 GB of memory" in t
          and "No encrypted (TLS) port" in t and "Solo: a block goes to the miner who found it" in t
          and "%d blocks after it was found" % stats["confirmations"] in t and "network fee of each payment is taken out" in t)
    check("coin: a pool that is not on the main network says so", ("not on the main network" in t) == (stats["network"] != "nostra-mainnet-1"))
    block_rows = pg.locator("main section").nth(2).locator("tbody tr")
    first = block_rows.first.inner_text() if block_rows.count() else ""
    check("coin: recent blocks, one row each, with mode and state", block_rows.count() == min(len(stats["blocks"]), 15) >= 1
          and {"pplns": "PPLNS", "solo": "Solo"}[stats["blocks"][0]["mode"]] in first and stats["blocks"][0]["status"] in first, first)
    pay = pg.locator("main section").nth(3)
    check("coin: recent payments, amount and network fee, a void payment left out", pay.locator("tbody tr").count() == min(len(kept), 15) >= 1
          and all(amount(x["amount"]) in pay.inner_text() and amount(x["fee"]) in pay.inner_text() for x in kept[:5]), pay.inner_text()[:300])
    check("coin: no payments-paused banner while payouts are on", ("Payments are paused" in t) == (not stats["payouts"]))
    pg.fill("#connect-address", MINER); pg.fill("#connect-worker", "rig1"); pg.wait_for_timeout(200)
    t2 = pg.inner_text("body")
    check("coin: address and worker go into both commands", all("--pool %s:%d --address %s --worker rig1" % (host, port, MINER) in t2 for port in (3349, 3350)))
    pg.fill("#connect-worker", "bad name!"); pg.wait_for_timeout(200)
    check("coin: unusable worker name refused", "--worker" not in pg.inner_text("body") and pg.locator(".hint.bad:visible").count() == 1)
    pg.fill("#connect-worker", "rig1")
    pg.screenshot(path=SHOTS + "/nostra_coin.png", full_page=True)
    with pg.expect_download() as taken:
        pg.click("a[href='/downloads/xtrapool-nostra-miner.zip']")
    check("coin: the link downloads the archive", taken.value.suggested_filename == "xtrapool-nostra-miner.zip", taken.value.suggested_filename)

    # ---- my miner
    t = go("#miner")
    options = pg.locator("#lookup-pool option").all_inner_texts()
    check("miner: Nostra offered beside the Miningcore pools", "Nostra — PPLNS · Solo" in options and any("Monero" in o for o in options), options)
    pg.select_option("#lookup-pool", "nostra"); pg.wait_for_timeout(300)
    check("miner: address typed on the coin page is proposed", pg.input_value("#lookup-address") == MINER, pg.input_value("#lookup-address")[:40])
    pg.fill("#lookup-address", MINER); pg.click("form.lookup button"); pg.wait_for_timeout(1500)
    t = pg.inner_text("body")
    d = get("/nostra/miner/" + MINER)
    check("miner: six tiles", pg.locator(".tiles .tile .label").all_inner_texts()
          == ["Hashrate", "Computers connected", "Shares", "Balance due", "Waiting for confirmations", "Total paid"], pg.locator(".tiles .tile .label").all_inner_texts())
    check("miner: paid and waiting amounts", amount(d["paid"]) + " N" in t and amount(d["pending"]) + " N" in t, {k: d[k] for k in ("paid", "pending", "balance")})
    tables = pg.locator("main .scroll")   # the computers, then the payments: a table, or its "nothing yet" line
    check("miner: one row per computer, with its mode", tables.nth(0).locator("tbody tr").count() == len(d["workers"]) >= 2
          and all(w["worker"] in tables.nth(0).inner_text() for w in d["workers"]) and "PPLNS" in tables.nth(0).inner_text(), tables.nth(0).inner_text())
    own = [x for x in d["payments"] if not x.get("void")]
    check("miner: payments of this address", tables.nth(1).locator("tbody tr").count() == len(own) >= 1
          and amount(own[0]["amount"]) in tables.nth(1).inner_text(), tables.nth(1).inner_text()[:200])
    pg.screenshot(path=SHOTS + "/nostra_miner.png", full_page=True)
    pg.fill("#lookup-address", MINER.upper().replace("0X", "0x")); pg.click("form.lookup button"); pg.wait_for_timeout(1200)
    check("miner: an address typed in capitals is the same address", "Computers connected" in pg.inner_text("body"))
    pg.fill("#lookup-address", "0x" + "ab" * 32); pg.click("form.lookup button"); pg.wait_for_timeout(1200)
    check("miner: unknown address", "No known activity for this address" in pg.inner_text("body"))
    for bad in ("<img src=x onerror=alert(1)>", MINER + ".rig1", MINER[:-1], "0x" + "g" * 64):
        pg.fill("#lookup-address", bad); pg.click("form.lookup button"); pg.wait_for_timeout(800)
        check("miner: what is not an address is refused, nothing injected (%s)" % bad[:12], "This is not a Nostra address" in pg.inner_text("body") and pg.locator("main img").count() == 0)
    pg.select_option("#lookup-pool", "xmr1"); pg.wait_for_timeout(500)
    check("miner: a Miningcore pool still works", "This is not a Nostra address" not in pg.inner_text("body"))

    # ---- calculator and phone width
    t = go("#calculator")
    check("calculator: Nostra not offered", "Nostra" not in " ".join(pg.locator("main select option").all_inner_texts()))
    phone = b.new_context(viewport={"width": 390, "height": 800}).new_page()
    phone.on("pageerror", lambda e: errors.append(str(e)))
    for hash_ in ("", "#nostra", "#miner"):
        phone.goto(BASE + "/" + hash_); phone.reload(); phone.wait_for_timeout(1200)
        check("phone (390 px): page %r does not overflow sideways" % hash_, phone.evaluate("document.documentElement.scrollWidth <= window.innerWidth"),
              phone.evaluate("[document.documentElement.scrollWidth, window.innerWidth]"))
    phone.goto(BASE + "/#nostra"); phone.reload(); phone.wait_for_timeout(1200)
    phone.screenshot(path=SHOTS + "/nostra_phone.png", full_page=True)
    b.close()

check("no console error, no page error", not errors, errors[:5])
bad = [r for r in results if not r[1]]
for name, ok, detail in results:
    print(("ok   " if ok else "FAIL ") + name + ("" if ok else "\n       " + detail[:600]))
print("\n%d checks, %d failed" % (len(results), len(bad)))
sys.exit(1 if bad else 0)
