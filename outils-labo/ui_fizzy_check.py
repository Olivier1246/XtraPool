"""Headless-browser check of the FIZZY pages of the public site: a pool that runs beside
Miningcore on another machine (fizzy_pool.py), declared in external.json and read through
the nginx relays /fizzy/stats, /fizzy/node and /fizzy/miner/.

Usage: ui_fizzy_check.py BASE_URL SHOTS_DIR MINER_ADDRESS
BASE_URL is the site as nginx serves it (for instance http://127.0.0.1:8080). The lab is the
one of fzy_lab_up.sh, after fzy_install_part.sh --fizzy-upstream: a private FIZZY chain where
the pool found blocks and paid MINER_ADDRESS, which still has a computer listed.
"""
import json, re, sys, urllib.request
from playwright.sync_api import sync_playwright

BASE, SHOTS, MINER = sys.argv[1].rstrip("/"), sys.argv[2], sys.argv[3]
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
get = lambda path: json.load(opener.open(BASE + path))
results, errors = [], []

def check(name, cond, detail=""):
    results.append((name, bool(cond), str(detail)))

def amount(units):
    """The site's way of writing an amount: at most 8 decimals, thousands separated."""
    text = ("%.8f" % (units / 1e8)).rstrip("0").rstrip(".")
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
    ext = [e for e in declared if e["id"] == "fizzy"]
    # Another pool beside Miningcore (Lataris) may be listed too: its own figures are added.
    others = [get(e["stats"]) for e in declared if e["kind"] == "ltr-pool"]
    site = get("/site.json")
    check("external.json lists FIZZY", len(ext) == 1 and ext[0]["kind"] == "fizzy-pool", ext)
    port = ext[0]["port"]
    stats = get("/fizzy/stats")
    node = get("/fizzy/node")
    host = site["stratumHost"]

    # ---- home
    t = go("")
    api = get("/api/pools")["pools"]
    shown = [c for c in site["coins"] if c["state"] == "on"]
    rows = pg.locator("main section").nth(1).locator("tbody tr")
    row = rows.filter(has_text="FIZZY")
    check("home: one FIZZY row", row.count() == 1, rows.count())
    rt = row.inner_text() if row.count() == 1 else ""
    check("home: row shows both algorithms, mode and fee", row.locator(".chip").all_inner_texts() == ["RandomX", "FIZZYHASH"] and "PPLNS" in rt and "%g%%" % stats["fee"] in rt, rt)
    cells = row.locator("td")
    check("home: one hashrate per algorithm for pool and network, never added",
          [cells.nth(i).locator("div[title]").evaluate_all("els => els.map(e => e.title)") for i in (4, 5)] == [["RandomX", "FIZZYHASH"]] * 2
          and rt.count("H/s") == 4, rt)
    check("home: miners of the pool", str(stats["miners"]) in rt.split(), rt)
    counters = [s.replace(",", "") for s in pg.locator(".stats .stat .value").all_inner_texts()]
    check("home: 'active coins' counts FIZZY", counters[0] == str(len(shown) + len(declared)) == str(rows.count()), counters)
    miners = sum(a["poolStats"]["connectedMiners"] for a in api) + stats["miners"] + sum(o["workers"]["connected"] for o in others)
    check("home: 'miners online' adds the FIZZY miners", counters[2] == str(miners), f"{counters} / {miners}")
    blocks = sum(a["totalBlocks"] for a in api) + stats["stats"]["blocks"] + sum(o["blocks"]["accepted"] for o in others)
    check("home: 'blocks found' adds the FIZZY blocks", counters[3] == str(blocks), f"{counters} / {blocks}")
    latest = pg.locator("main section").nth(2).inner_text()
    check("home: latest blocks include FIZZY ones with their state", "fizzy" in latest and "FZY" in latest and ("confirmed" in latest or "pending" in latest), latest[:200])
    check("home: one badge and one Mine link per row", pg.locator("main .badge").count() == rows.count() == pg.locator("main td a.btn").count())
    fits = pg.evaluate("(() => { const s = document.querySelector('main section:nth-of-type(2) .scroll'); return [s.scrollWidth, s.clientWidth]; })()")
    check("home: the table fits 1180 px without scrolling", fits[0] <= fits[1] and pg.evaluate("document.documentElement.scrollWidth <= window.innerWidth"), fits)
    pg.screenshot(path=SHOTS + "/fizzy_home.png", full_page=True)

    # ---- coin page
    t = go("#fizzy")
    tiles = pg.locator(".tiles .tile")
    labels = pg.locator(".tiles .tile .label").all_inner_texts()
    check("coin: eight tiles, two algorithms each for pool and network", tiles.count() == 8
          and [l for l in labels if "RandomX" in l].__len__() == 2 and [l for l in labels if "FIZZYHASH" in l].__len__() == 2, labels)
    check("coin: header chips (fee, minimum payout)", "fee %g%%" % stats["fee"] in t and "minimum payout %g FZY" % stats["payout_min"] in t)
    seconds = ext[0]["blockSeconds"]
    net = node["diffs"]["fizzy"] / seconds
    check("coin: network hashrate from the node's difficulty", "difficulty " in t and ("%.2f" % net).rstrip("0").rstrip(".") in t.replace(",", ""), f"{net} / {node['diffs']}")
    check("coin: block height", "{:,}".format(stats["height"]) in t)
    check("coin: blocks found", "{:,}".format(stats["stats"]["blocks"]) in pg.locator(".tiles .tile").nth(7).inner_text())
    url = "http://%s:%d" % (host, port)
    check("coin: pool address as the miner takes it", url in t, url)
    check("coin: command with placeholders", "python fizzy_miner.py --pool %s --address FZY_YOUR_ADDRESS --worker NAME --algo rx" % url in t)
    check("coin: limits (own miner, PPLNS only, confirmations, network fee)", "not Stratum" in t and "PPLNS only" in t
          and "%d blocks after it was found" % stats["confirmations"] in t and "%g%% transaction fee" % stats["tx_fee"] in t)
    check("coin: link to the project's releases", pg.locator("a[href='https://github.com/brucebogue35-web/FIZZY/releases']").count() == 1)
    block_rows = pg.locator("main section").nth(2).locator("tbody tr")
    listed = [x for x in stats["blocks"] if x["accepted"]]
    check("coin: recent blocks, one row each, with algorithm and state", block_rows.count() == len(listed)
          and {"fizzy": "FIZZYHASH", "rx": "RandomX"}[listed[0]["algo"]] in block_rows.first.inner_text()
          and ("confirmed" if listed[0]["status"] == "confirmed" else "orphaned" if listed[0]["status"] == "orphaned" else "pending") in block_rows.first.inner_text(),
          block_rows.first.inner_text())
    pay_rows = pg.locator("main section").nth(3).locator("tbody tr")
    check("coin: recent payments, amount and network fee", pay_rows.count() == len(stats["payments"])
          and all(amount(x["amount"]) in pg.locator("main section").nth(3).inner_text() and amount(x["fee"]) in pg.locator("main section").nth(3).inner_text() for x in stats["payments"]),
          pg.locator("main section").nth(3).inner_text()[:300])
    check("coin: no payments-paused banner while payouts are on", ("Payments are paused" in t) == (not stats["payouts"]))
    pg.fill("#connect-address", MINER); pg.fill("#connect-worker", "rig1"); pg.wait_for_timeout(200)
    t2 = pg.inner_text("body")
    check("coin: address and worker go into the command", "--address %s --worker rig1 --algo rx" % MINER in t2)
    pg.fill("#connect-worker", "bad name!"); pg.wait_for_timeout(200)
    check("coin: unusable worker name refused", "--worker NAME" in pg.inner_text("body") and pg.locator(".hint.bad:visible").count() == 1)
    pg.fill("#connect-worker", "rig1")
    pg.screenshot(path=SHOTS + "/fizzy_coin.png", full_page=True)

    # ---- my miner
    t = go("#miner")
    options = pg.locator("#lookup-pool option").all_inner_texts()
    check("miner: FIZZY offered beside the Miningcore pools", "FIZZY — PPLNS" in options and any("Monero" in o for o in options), options)
    pg.select_option("#lookup-pool", "fizzy"); pg.wait_for_timeout(300)
    check("miner: address typed on the coin page is proposed", pg.input_value("#lookup-address") == MINER, pg.input_value("#lookup-address"))
    pg.fill("#lookup-address", MINER); pg.click("form.lookup button"); pg.wait_for_timeout(1500)
    t = pg.inner_text("body")
    d = get("/fizzy/miner/" + MINER)
    check("miner: eight tiles", pg.locator(".tiles .tile").count() == 8, pg.locator(".tiles .tile .label").all_inner_texts())
    check("miner: paid, due and waiting amounts", amount(round(d["paid"] * 1e8)) + " FZY" in t and "Balance due" in t and "Waiting for confirmations" in t, d)
    tables = pg.locator("main .scroll")   # the computers, then the payments: a table, or its "nothing yet" line
    check("miner: one row per computer", tables.nth(0).locator("tbody tr").count() == len(d["workers"]) >= 1
          and all(w["name"] in tables.nth(0).inner_text() for w in d["workers"]), tables.nth(0).inner_text())
    check("miner: payments of this address", tables.nth(1).locator("tbody tr").count() == len(d["payments"]) >= 1
          and amount(d["payments"][0]["amount"]) in tables.nth(1).inner_text(), tables.nth(1).inner_text())
    pg.screenshot(path=SHOTS + "/fizzy_miner.png", full_page=True)
    pg.fill("#lookup-address", "FZY" + "0" * 40); pg.click("form.lookup button"); pg.wait_for_timeout(1200)
    check("miner: unknown address", "No known activity for this address" in pg.inner_text("body"))
    pg.fill("#lookup-address", "<img src=x onerror=alert(1)>"); pg.click("form.lookup button"); pg.wait_for_timeout(800)
    check("miner: what is not an address is refused, nothing injected", "This is not a FIZZY address" in pg.inner_text("body") and pg.locator("main img").count() == 0)
    pg.select_option("#lookup-pool", "xmr1"); pg.wait_for_timeout(500)
    check("miner: a Miningcore pool still works", "This is not a FIZZY address" not in pg.inner_text("body"))

    # ---- calculator and phone width
    t = go("#calculator")
    check("calculator: FIZZY not offered", "FIZZY" not in " ".join(pg.locator("main select option").all_inner_texts()))
    phone = b.new_context(viewport={"width": 390, "height": 800}).new_page()
    phone.on("pageerror", lambda e: errors.append(str(e)))
    for hash_ in ("", "#fizzy"):
        phone.goto(BASE + "/" + hash_); phone.reload(); phone.wait_for_timeout(1200)
        check("phone %r: no horizontal scroll" % hash_, phone.evaluate("document.documentElement.scrollWidth <= window.innerWidth"),
              phone.evaluate("document.documentElement.scrollWidth"))
    phone.screenshot(path=SHOTS + "/fizzy_phone.png", full_page=True)
    b.close()

check("no console error", not errors, errors[:5])
width = max(len(name) for name, _, _ in results)
for name, ok, detail in results:
    print("%-*s %s%s" % (width, name, "OK" if ok else "FAILED", "" if ok else "  " + detail[:300]))
failed = [name for name, ok, _ in results if not ok]
print("%d checks, %d failed" % (len(results), len(failed)))
sys.exit(1 if failed else 0)
