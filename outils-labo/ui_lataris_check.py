"""Headless-browser check of the Lataris pages of the public site: a pool that runs beside
Miningcore (ltr-pool), declared in external.json and read through the nginx relay.

Usage: ui_lataris_check.py BASE_URL SHOTS_DIR MINER_ADDRESS
BASE_URL is the site as nginx serves it (for instance http://127.0.0.1:8080). The lab must
have Miningcore answering /api/pools, ltr-pool answering /lataris/stats with one miner, and
xtrapool-ltr answering /lataris/pool and /lataris/miner/ for MINER_ADDRESS, an address that
has shares, blocks and payments.
"""
import json, sys, urllib.request
from playwright.sync_api import sync_playwright

BASE, SHOTS, MINER = sys.argv[1].rstrip("/"), sys.argv[2], sys.argv[3]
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
    def go(hash_):
        pg.goto(BASE + "/" + hash_); pg.reload(); pg.wait_for_timeout(1500); return pg.inner_text("body")

    ext = get("/external.json")["pools"]
    site = get("/site.json")
    check("external.json lists Lataris", len(ext) == 1 and ext[0]["id"] == "lataris", ext)
    port = ext[0]["port"]

    # ---- home
    before = get("/lataris/stats")
    t = go("")
    after = get("/lataris/stats")
    api = get("/api/pools")["pools"]
    shown = [c for c in site["coins"] if c["state"] == "on"]
    ids = {pl["id"] for c in shown for pl in c["pools"]}
    api = [a for a in api if a["id"] in ids]
    rows = pg.locator("main section").nth(1).locator("tbody tr")
    row = rows.filter(has_text="Lataris")
    check("home: one Lataris row", row.count() == 1, rows.count())
    rt = row.inner_text() if row.count() == 1 else ""
    check("home: row shows algorithm, mode and fee", "RandomX-LTR" in rt and "PPLNS" in rt and "%g%%" % (after["fee_bps"] / 100) in rt, rt)
    check("home: row shows a pool hashrate and the miners", "H/s" in rt and str(after["workers"]["connected"]) in rt.split(), rt)
    stats = [s.replace(",", "") for s in pg.locator(".stats .stat .value").all_inner_texts()]
    check("home: 'active coins' counts Lataris", stats[0] == str(len(shown) + 1) == str(rows.count()), stats)
    open_pools = sum(1 for c in shown for pl in c["pools"] if pl["stratum"] or pl["minedVia"]) + 1
    check("home: 'open pools' counts Lataris", stats[1] == str(open_pools), f"{stats} / {open_pools}")
    miners = sum(a["poolStats"]["connectedMiners"] for a in api) + after["workers"]["connected"]
    check("home: 'miners online' adds the Lataris miners", stats[2] == str(miners), f"{stats} / {miners}")
    base_blocks = sum(a["totalBlocks"] for a in api)
    lo, hi = base_blocks + before["blocks"]["accepted"], base_blocks + after["blocks"]["accepted"]
    check("home: 'blocks found' adds the Lataris blocks", lo <= int(stats[3]) <= hi, f"{stats[3]} in [{lo}, {hi}]")
    latest = pg.locator("main section").nth(2).inner_text()
    check("home: latest blocks include Lataris ones, marked accepted", "lataris" in latest and "accepted" in latest and "LTR" in latest)
    check("home: one badge and one Mine link per row", pg.locator("main .badge").count() == rows.count() == pg.locator("main td a.btn").count())
    # ---- the four indicators added to the home table
    heads = [h.upper() for h in pg.locator("main section").nth(1).locator("thead th").all_inner_texts()]
    check("home: columns 'Blocks 24 h' and 'Effort'", "BLOCKS 24 H" in heads and "EFFORT" in heads, heads)
    service = get("/lataris/pool")
    cells = [c.strip() for c in row.locator("td").all_inner_texts()]
    blocks_cell = cells[heads.index("BLOCKS 24 H")].replace(",", "")
    check("home: Lataris blocks of the last 24 h come from the miner service", blocks_cell.split("\n")[0] in (str(service["blocks24h"]), str(get("/lataris/pool")["blocks24h"])) and "last " in blocks_cell, blocks_cell)
    check("home: Lataris share of the network under the pool hashrate", "of network" in cells[heads.index("POOL HASHRATE")], cells[heads.index("POOL HASHRATE")])
    effort_cell = cells[heads.index("EFFORT")]
    check("home: Lataris effort shown only for a round seen from its start", (effort_cell.endswith("%")) == bool(service["round"]["complete"]), f"{effort_cell} / {service['round']}")
    for coin in shown:
        r = rows.filter(has_text=coin["label"]).first
        c = [x.strip() for x in r.locator("td").all_inner_texts()]
        apis = [a for a in api if a["id"] in {pl["id"] for pl in coin["pools"]}]
        lists = [get("/api/pools/%s/blocks?page=0&pageSize=100" % a["id"]) for a in apis]
        import datetime
        day_ago = datetime.datetime.now(datetime.timezone.utc) - datetime.timedelta(hours=24)
        recent = sum(1 for l in lists for b in l if datetime.datetime.fromisoformat(b["created"].replace("Z", "+00:00")) > day_ago)
        check("home: %s blocks of the last 24 h are counted in the API's latest blocks" % coin["label"], c[heads.index("BLOCKS 24 H")].split("\n")[0].replace(",", "").rstrip("+") == str(recent), f"{c[heads.index('BLOCKS 24 H')]} / {recent}")
        pplns = [a for a in apis if any(pl["id"] == a["id"] and pl["scheme"] == "PPLNS" for pl in coin["pools"])]
        want = "—" if not (pplns and pplns[0].get("lastPoolBlockTime")) else "%"
        check("home: %s effort is the PPLNS pool's" % coin["label"], c[heads.index("EFFORT")].endswith(want), f"{c[heads.index('EFFORT')]} / {[(a['id'], a.get('poolEffort'), a.get('lastPoolBlockTime')) for a in apis]}")
    fits = pg.evaluate("(() => { const b = document.querySelector('main .coins'); return b.scrollWidth <= b.clientWidth; })()")
    check("home: the ten columns fit a 1180 px window without scrolling the table", fits)
    pg.screenshot(path=SHOTS + "/lataris-home.png", full_page=True)

    # ---- the coin page
    t = go("#lataris")
    s = get("/lataris/stats")
    main = pg.inner_text("main")
    check("page: title, chips", pg.locator("main h1").inner_text() == "Lataris" and all(x in main for x in ("LTR", "RandomX-LTR", "PPLNS", "fee 1%", "minimum payout 10 LTR")), main[:200])
    check("page: eight tiles", pg.locator("main .tile").count() == 8, pg.locator("main .tile").count())
    tiles = dict(zip([x.upper() for x in pg.locator("main .tile .label").all_inner_texts()], pg.locator("main .tile .value").all_inner_texts()))
    check("page: job height is the one of /stats", tiles.get("JOB HEIGHT", "").replace(",", "") in (str(s["job"]["height"]), str(before["job"]["height"])) or abs(int(tiles.get("JOB HEIGHT", "0").replace(",", "")) - s["job"]["height"]) < 400, tiles)
    check("page: miners online is workers.connected", tiles.get("MINERS ONLINE") == str(s["workers"]["connected"]), tiles)
    check("page: block reward in LTR", tiles.get("BLOCK REWARD") == "%g LTR" % (s["job"]["coinbase_value"] / 1e8), tiles)
    service = get("/lataris/pool")
    check("page: network hashrate is the one measured over the latest blocks", "H/s" in tiles.get("NETWORK HASHRATE", "") and "work of the last %d blocks" % service["network"]["blocks"] in main, tiles)
    command = f"ltr-miner --pool {site['stratumHost']}:{port} --user lt1YOUR_ADDRESS --worker NAME --large-pages"
    check("page: the connection command", command in main, command)
    link = pg.locator("main a[href^='https://github.com/lataris-network/lataris/releases/tag/v']")
    check("page: link to the miner's download page", link.count() == 1 and ext[0]["minerVersion"] in link.inner_text(), link.count())
    for words in ("Only the command-line ltr-miner", "no solo mode", "no encrypted (TLS) port", "At most 4 connections per IP address",
                  "once a day", "once 10 LTR are due", "1,000 blocks after it was found", '"My miner" shows your address as a whole'):
        check("page: says « %s »" % words, words in main)
    recent = pg.locator("main section").nth(2).locator("tbody tr")
    check("page: recent blocks listed", recent.count() == len(s["blocks"]["recent"]) and recent.count() > 0, recent.count())
    check("page: no chart", pg.locator("figure.chart").count() == 0)
    pg.screenshot(path=SHOTS + "/lataris-page.png", full_page=True)

    # ---- other pages keep to Miningcore's pools
    # ---- My miner, for an address of the pool beside Miningcore
    go("#miner")
    check("My miner: Lataris is offered", "Lataris — PPLNS" in pg.locator("#lookup-pool").inner_text())
    def look(address):
        pg.select_option("#lookup-pool", "lataris"); pg.wait_for_timeout(600)
        pg.fill("#lookup-address", address); pg.click("form.lookup button[type=submit]"); pg.wait_for_timeout(1500)
        return pg.inner_text("main")
    t = look(MINER)
    d = get("/lataris/miner/" + MINER)
    ltr = lambda units: ("%.8f" % (units / 1e8)).rstrip("0").rstrip(".")
    shown = lambda text: text.replace(",", "")
    tiles = dict(zip([x.upper() for x in pg.locator("main .tile .label").all_inner_texts()], pg.locator("main .tile .value").all_inner_texts()))
    check("My miner: eight tiles", len(tiles) == 8, tiles)
    check("My miner: total paid is the journal's confirmed amount", shown(tiles.get("TOTAL PAID", "")) == ltr(d["paid"]["confirmed"]) + " LTR", f"{tiles.get('TOTAL PAID')} / {d['paid']}")
    check("My miner: balance due is spendable minus paid", shown(tiles.get("BALANCE DUE", "")) == ltr(d["due"]) + " LTR" and d["due"] == d["earned"]["payable"] - d["paid"]["confirmed"] - d["paid"]["pending"], f"{tiles.get('BALANCE DUE')} / {d['due']}")
    check("My miner: not yet spendable", shown(tiles.get("NOT YET SPENDABLE", "")) == ltr(d["earned"]["immature"]) + " LTR", tiles.get("NOT YET SPENDABLE"))
    check("My miner: shares of the last 24 h", shown(tiles.get("SHARES ACCEPTED", "")) == str(d["shares"]["h24"]) and d["shares"]["h24"] > 0, tiles.get("SHARES ACCEPTED"))
    check("My miner: a hashrate and a last share", "H/s" in tiles.get("HASHRATE", "") and "ago" in tiles.get("LAST SHARE", ""), tiles)
    check("My miner: hashrate chart", pg.locator("main figure.chart").count() == 1)
    tables = pg.locator("main table")
    check("My miner: blocks and payments listed", tables.count() == 2 and tables.nth(0).locator("tbody tr").count() == len(d["blocks"]) and tables.nth(1).locator("tbody tr").count() == len(d["payments"]) > 0,
          f"{tables.count()} tables")
    check("My miner: says what is not known", "all machines together" in t and "nothing is known before" in t)
    pg.screenshot(path=SHOTS + "/lataris-miner.png", full_page=True)
    t = look("lt1pthisaddressneverminedhere0000")
    check("My miner: unknown address", "No known activity for this address" in t)
    t = look("LT1P<script>alert(1)</script>")
    check("My miner: what is not an address is refused, nothing injected", "This is not a Lataris address" in t and pg.locator("main script").count() == 0)
    pg.select_option("#lookup-pool", index=0); pg.wait_for_timeout(800)
    check("My miner: a Miningcore pool is still offered and opens", "Zecnero" in pg.locator("#lookup-pool").inner_text())
    go("#calculator"); check("Calculator: Lataris is not offered", "Lataris" not in pg.inner_text("main"))
    go("#zecnero"); check("a Miningcore coin page still opens", pg.locator("main h1").inner_text() == "Zecnero" and pg.locator("main .tile").count() == 8)

    # ---- connection values filled from what the visitor types
    fresh = b.new_context(viewport={"width": 1180, "height": 900}).new_page()
    fresh.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    fresh.on("pageerror", lambda e: errors.append(str(e)))
    def open_(hash_):
        fresh.goto(BASE + "/" + hash_); fresh.reload(); fresh.wait_for_timeout(1500)
    open_("#lataris")
    code = lambda: fresh.locator("main .connect dl code").all_inner_texts()
    check("prefill: empty fields leave the placeholders", any("--user lt1YOUR_ADDRESS --worker NAME" in t for t in code()), code())
    fresh.fill("#connect-address", "lt1ptestaddressforthelab0000000000"); fresh.fill("#connect-worker", "rig-7")
    check("prefill: the ltr-miner command takes the address and the worker", any("--user lt1ptestaddressforthelab0000000000 --worker rig-7 --large-pages" in t for t in code()), code())
    fresh.fill("#connect-worker", "rig 7; rm -rf /")
    check("prefill: an unusable worker name is refused and not put in the command", any("--worker NAME" in t for t in code()) and fresh.locator("main .identity .hint.bad:visible").count() == 1, code())
    open_("#lataris")
    check("prefill: kept after a reload, the refused value is not", fresh.input_value("#connect-address") == "lt1ptestaddressforthelab0000000000" and fresh.input_value("#connect-worker") == "rig-7", fresh.input_value("#connect-worker"))
    open_("#miner"); fresh.select_option("#lookup-pool", "lataris"); fresh.wait_for_timeout(700)
    check("prefill: 'My miner' takes the address typed on the coin page", fresh.input_value("#lookup-address") == "lt1ptestaddressforthelab0000000000", fresh.input_value("#lookup-address"))
    open_("#zecnero")
    check("prefill: a Miningcore coin starts with its placeholders", any(t.endswith("_ADDRESS.worker_name") for t in code()), code())
    fresh.fill("#connect-address", "zmr1labaddress0000"); fresh.fill("#connect-worker", "box_2")
    check("prefill: the username is ADDRESS.WORKER", "zmr1labaddress0000.box_2" in code(), code())
    fresh.fill("#connect-address", "<img src=x onerror=alert(1)>")
    check("prefill: markup typed as an address is refused, nothing injected", any(t.endswith("_ADDRESS.box_2") for t in code()) and fresh.locator("main img").count() == 0, code())
    open_("#lataris")
    check("prefill: each coin keeps its own values", fresh.input_value("#connect-worker") == "rig-7")
    fresh.screenshot(path=SHOTS + "/lataris-prefill.png", full_page=True)

    # ---- phone
    phone = b.new_context(viewport={"width": 390, "height": 800}).new_page()
    phone.on("pageerror", lambda e: errors.append(str(e)))
    for h in ("", "#lataris", "#miner"):
        phone.goto(BASE + "/" + h); phone.reload(); phone.wait_for_timeout(1500)
        wide = phone.evaluate("document.documentElement.scrollWidth > document.documentElement.clientWidth")
        check("phone (390 px): no horizontal scrolling on '%s'" % h, not wide)
    phone.screenshot(path=SHOTS + "/lataris-phone.png", full_page=True)
    b.close()

check("no error in the browser console", not errors, errors[:3])
bad = [r for r in results if not r[1]]
for name, ok, detail in results:
    print(("ok   " if ok else "FAIL ") + name + ("" if ok else "  -> " + detail))
print(f"{len(results) - len(bad)}/{len(results)} checks passed")
sys.exit(1 if bad else 0)
