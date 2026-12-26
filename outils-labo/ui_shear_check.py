"""Headless-browser check of the Shear pages of the public site: a pool that runs beside
Miningcore on another machine (the Shear project's own pool server, behind its front),
declared in external.json and read through the nginx relays /shear/stats and /shear/miner/.

Usage: ui_shear_check.py BASE_URL SHOTS_DIR WORKER_NAME MINING_TAG
BASE_URL is the site as nginx serves it (for instance http://127.0.0.1:8080). The lab is the
one of shear_lab_up.sh, after api_install_part.sh --shear-upstream and shear_lab_up.sh relay:
a private Shear chain where a miner named WORKER_NAME mines through this machine's port
(shear_lab_up.sh miner MINING_TAG WORKER_NAME) and the pool has found blocks.
"""
import json, sys, urllib.request
from playwright.sync_api import sync_playwright

BASE, SHOTS, WORKER, TAG = sys.argv[1].rstrip("/"), sys.argv[2], sys.argv[3], sys.argv[4]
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

    declared = get("/external.json")["pools"]
    ext = [e for e in declared if e["id"] == "shear"]
    site = get("/site.json")
    check("external.json lists Shear with one port", len(ext) == 1 and ext[0]["kind"] == "shear-pool" and ext[0]["port"] == 3346
          and "pplnsPort" not in ext[0], ext)
    stats = get("/shear/stats")
    sh = stats["shear"]
    host = site["stratumHost"]
    fee = "%g" % stats["fee_percent"]

    # ---- home
    t = go("")
    rows = pg.locator("main section").nth(1).locator("tbody tr")
    row = rows.filter(has_text="Shear")
    check("home: one Shear row", row.count() == 1, rows.count())
    rt = row.inner_text() if row.count() == 1 else ""
    check("home: algorithm, how it shares, fee", row.locator(".chip").all_inner_texts() == ["ShearHash v3 (RandomX)"]
          and "Shared" in rt and fee + "%" in rt and "PPLNS" not in rt, rt)
    check("home: rates in hashes per second", "H/s" in rt and "tickets" not in rt, rt)
    latest = pg.locator("main section").nth(2).inner_text()
    check("home: latest blocks include Shear ones with their state", "shear" in latest and ("confirmed" in latest or "pending" in latest), latest[:200])
    check("home: one badge and one Mine link per row", pg.locator("main .badge").count() == rows.count() == pg.locator("main td a.btn").count())
    fits = pg.evaluate("(() => { const s = document.querySelector('main section:nth-of-type(2) .scroll'); return [s.scrollWidth, s.clientWidth]; })()")
    check("home: the table fits 1180 px without scrolling", fits[0] <= fits[1] and pg.evaluate("document.documentElement.scrollWidth <= window.innerWidth"), fits)
    check("home: no payouts-paused or offline line for Shear in the ticker", "Shear: payouts paused" not in t and "Shear pool offline" not in t)
    pg.screenshot(path=SHOTS + "/shear_home.png", full_page=True)

    # ---- coin page
    t = go("#shear")
    labels = pg.locator(".tiles .tile .label").all_inner_texts()
    check("coin: tiles", labels == ["Pool rate", "Workers online", "Last block found", "Network rate", "Block height", "Blocks found", "Shares"], labels)
    chips = pg.locator(".head .chip").all_inner_texts()
    check("coin: header chips (symbol, algorithm, fee, no custody)", chips == ["SHE", "ShearHash v3 (RandomX)", "fee %s%%" % fee, "no custody"], chips)
    check("coin: block height", "{:,}".format(sh["height"]) in t or str(sh["height"]) in t)
    check("coin: command with placeholders, one port, the pool's fee as --max-fee",
          "shear-k --claim-key shc1YOUR_MINING_TAG --pool %s:3346 --worker NAME --max-fee %s" % (host, fee) in t, t[t.find("shear-k"):t.find("shear-k") + 140])
    check("coin: what a miner must know (no payment, the shares file, the fee, one port, no TLS, worker names)",
          "holds no coins and makes no payment" in t and "sheark-shares.jsonl" in t and "Import mined shares" in t
          and "taken by the chain out of each share" in t and "no PPLNS or solo choice" in t and "No encrypted (TLS) port" in t
          and "two miners using the same name are counted together" in t)
    check("coin: no payment section and no minimum payout", "Recent payments" not in t and "minimum payout" not in t and "Payments are paused" not in t)
    check("coin: link to the project's releases", pg.locator("a[href='https://github.com/r45ku1/SHEAR/releases']").count() == 1)
    check("coin: a pool that is not on the main network says so", ("not on the main network" in t) == (stats["network"] != "mainnet"))
    block_rows = pg.locator("main section").nth(2).locator("tbody tr")
    first = block_rows.first.inner_text() if block_rows.count() else ""
    check("coin: recent blocks, one row each, with their state", block_rows.count() == len(sh["recentBlocks"]) >= 1
          and (sh["recentBlocks"][0]["status"] in first), first)
    pg.fill("#connect-address", TAG); pg.fill("#connect-worker", WORKER); pg.wait_for_timeout(200)
    t2 = pg.inner_text("body")
    check("coin: tag and worker go into the command", "shear-k --claim-key %s --pool %s:3346 --worker %s --max-fee %s" % (TAG, host, WORKER, fee) in t2)
    pg.fill("#connect-worker", "bad.name"); pg.wait_for_timeout(200)
    check("coin: a worker name with a dot is refused (Shear takes letters, digits, _ and -)", "--worker NAME" in pg.inner_text("body") and pg.locator(".hint.bad:visible").count() == 1)
    pg.fill("#connect-worker", WORKER)
    pg.fill("#connect-address", "shc1tooshort"); pg.wait_for_timeout(200)
    check("coin: what is not a mining tag is refused", "--claim-key shc1YOUR_MINING_TAG" in pg.inner_text("body") and pg.locator(".hint.bad:visible").count() == 1)
    pg.fill("#connect-address", TAG); pg.wait_for_timeout(200)
    pg.screenshot(path=SHOTS + "/shear_coin.png", full_page=True)

    # ---- my miner
    t = go("#miner")
    options = pg.locator("#lookup-pool option").all_inner_texts()
    check("miner: Shear offered beside the Miningcore pools, by worker name", "Shear — by worker name" in options and any("Monero" in o for o in options), options)
    pg.select_option("#lookup-pool", "shear"); pg.wait_for_timeout(400)
    form = pg.locator("form.lookup").inner_text()
    check("miner: the field asks for a worker name, not an address", "Worker name" in form and "Wallet address" not in form, form)
    check("miner: the worker name typed on the coin page is proposed, never the mining tag", pg.input_value("#lookup-address") == WORKER, pg.input_value("#lookup-address")[:40])
    pg.fill("#lookup-address", WORKER); pg.click("form.lookup button"); pg.wait_for_timeout(1500)
    t = pg.inner_text("body")
    d = get("/shear/miner/" + WORKER)
    check("miner: six tiles", pg.locator(".tiles .tile .label").all_inner_texts()
          == ["Rate", "Connected", "Shares", "Blocks", "First seen", "Last share or login"], pg.locator(".tiles .tile .label").all_inner_texts())
    check("miner: connected, with its shares", d["connected"] is True and "yes" in pg.locator(".tiles .tile").nth(1).inner_text()
          and d["accepted"] >= 1, d)
    check("miner: says where the earnings are", "holds no coins and knows no wallet" in t and "sheark-shares.jsonl" in t)
    pg.screenshot(path=SHOTS + "/shear_miner.png", full_page=True)
    before_unknown = list(errors)
    pg.fill("#lookup-address", "nobody-here"); pg.click("form.lookup button"); pg.wait_for_timeout(1200)
    check("miner: unknown worker name", "has not seen this worker name" in pg.inner_text("body"))
    for bad in ("<img src=x onerror=alert(1)>", TAG, "rig 1", "rig.1"):
        pg.fill("#lookup-address", bad); pg.click("form.lookup button"); pg.wait_for_timeout(800)
        check("miner: what is not a worker name is refused, nothing injected (%s)" % bad[:12], "This is not a worker name" in pg.inner_text("body") and pg.locator("main img").count() == 0)
    pg.select_option("#lookup-pool", "xmr1"); pg.wait_for_timeout(500)
    form = pg.locator("form.lookup").inner_text()
    check("miner: a Miningcore pool still asks for a wallet address", "Wallet address" in form and "This is not a worker name" not in pg.inner_text("body"), form)

    # ---- calculator and phone width
    t = go("#calculator")
    check("calculator: Shear not offered", "Shear" not in " ".join(pg.locator("main select option").all_inner_texts()))
    phone = b.new_context(viewport={"width": 390, "height": 800}).new_page()
    phone.on("pageerror", lambda e: errors.append(str(e)))
    for hash_ in ("", "#shear", "#miner"):
        phone.goto(BASE + "/" + hash_); phone.reload(); phone.wait_for_timeout(1200)
        check("phone (390 px): page %r does not overflow sideways" % hash_, phone.evaluate("document.documentElement.scrollWidth <= window.innerWidth"),
              phone.evaluate("[document.documentElement.scrollWidth, window.innerWidth]"))
    phone.goto(BASE + "/#shear"); phone.reload(); phone.wait_for_timeout(1200)
    phone.screenshot(path=SHOTS + "/shear_phone.png", full_page=True)
    b.close()

# The pool answers 404 for a name it has not seen: the browser notes it, the page says it in words.
check("no console error, no page error (but the 404 of the unknown worker name)", not before_unknown
      and all("status of 404" in e for e in errors), errors[:5])
bad = [r for r in results if not r[1]]
for name, ok, detail in results:
    print(("ok   " if ok else "FAIL ") + name + ("" if ok else "\n       " + detail[:600]))
print("\n%d checks, %d failed" % (len(results), len(bad)))
sys.exit(1 if bad else 0)
