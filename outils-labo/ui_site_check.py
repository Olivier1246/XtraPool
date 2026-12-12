"""Headless-browser check of the public site (English, dark style): home, coin page, miner page, calculator.

Usage: ui_site_check.py BASE_URL POOL_ID MINER_ADDRESS
The pool must be a Bitcoin PPLNS pool with the history written by lab_history.sql for
that miner address (30 days of pool statistics, three machines).
The lab site is reached by its name; Chrome is told where that name lives.
"""
import json, sys, urllib.request
from playwright.sync_api import sync_playwright

BASE, POOL, MINER = sys.argv[1], sys.argv[2], sys.argv[3]
HOST = BASE.split("//")[1].split("/")[0]
results, errors = [], []

def check(name, cond, detail=""):
    results.append((name, bool(cond), detail))

with sync_playwright() as p:
    b = p.chromium.launch(executable_path="/usr/bin/google-chrome",
                          args=["--no-sandbox", "--no-proxy-server", f"--host-resolver-rules=MAP {HOST} 127.0.0.1"])
    ctx = b.new_context(viewport={"width": 1180, "height": 900}, ignore_https_errors=True)
    pg = ctx.new_page()
    pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    pg.on("pageerror", lambda e: errors.append(str(e)))
    def go(hash_):
        pg.goto(BASE + "/" + hash_); pg.wait_for_timeout(1200); return pg.inner_text("body")

    # ---- pages that existed before the charts
    t = go("")
    site = json.load(urllib.request.build_opener(urllib.request.ProxyHandler({})).open("http://127.0.0.1:4000/api/pools"))
    listed = pg.locator("main section").nth(1).locator("tbody tr").count()
    check("home: hero and four counters", "Multi-coin mining pool" in t and pg.locator(".stats .stat").count() == 4, str(pg.locator(".stats .stat").count()))
    stats = pg.locator(".stats .stat .value").all_inner_texts()
    check("home: 'active coins' counter equals the rows of the coin table", listed >= 1 and stats and stats[0] == str(listed), f"{stats} / {listed} rows")
    miners = sum(p["poolStats"]["connectedMiners"] for p in site["pools"])
    check("home: 'miners online' is the API total", len(stats) == 4 and stats[2] == str(miners), f"{stats} / {miners}")
    check("home: one badge and one Mine link per coin", pg.locator("main .badge").count() == listed and pg.locator("main td a.btn").count() == listed, f"{pg.locator('main .badge').count()} badges, {pg.locator('main td a.btn').count()} links, {listed} rows")
    check("home: a coin without statistics says so", "statistics unavailable" in t)
    check("home: latest blocks with an effort column", "LATEST BLOCKS FOUND" in t.upper() and "EFFORT" in t.upper())
    check("home: nothing left in French", not any(w in t for w in ("Monnaie", "mineur", "Calculateur", "il y a", "frais", "Aucun")))
    pg.screenshot(path="/tmp/ui-home.png", full_page=True)
    go("#mineur"); check("old French address #mineur still opens My miner", "My miner" in pg.inner_text("main"))
    t = go("#monnaie-inconnue")
    check("unknown coin handled", "Coin unavailable" in t and pg.locator("figure.chart").count() == 0)
    go("#miner")
    pg.fill("#lookup-address", "<img src=x onerror=1>"); pg.get_by_role("button", name="Show").click(); pg.wait_for_timeout(1200)
    check("unknown address handled, no HTML injected", "No known activity for this address" in pg.inner_text("body") and pg.locator("main img").count() == 0)

    # ---- pool page
    t = go("#bitcoin")
    if pg.get_by_role("tab", name="PPLNS").count():
        pg.get_by_role("tab", name="PPLNS").click(); pg.wait_for_timeout(1200); t = pg.inner_text("body")
    check("pool: 8 tiles", pg.locator(".tiles .tile").count() == 8, str(pg.locator(".tiles .tile").count()))
    check("pool: 3 charts", pg.locator("figure.chart svg.draw").count() == 3, str(pg.locator("figure.chart svg.draw").count()))
    check("pool: hashrate line and area drawn", pg.locator("figure.chart polyline.line.s1").count() >= 1 and pg.locator("polygon.area").count() >= 1)
    check("pool: network chart has two scales", "right scale" in t and "left scale" in t)
    check("pool: hourly note", "One point per hour." in t)
    check("pool: connection box in English", "Connect your miner" in t and "stratum+tcp://" in t and "YOUR_BTC_ADDRESS.worker_name" in t)
    check("pool: effort column", "EFFORT" in t.upper())
    pg.screenshot(path="/tmp/ui-pool-day.png", full_page=True)
    pg.get_by_role("button", name="30 days").click(); pg.wait_for_timeout(1200); t = pg.inner_text("body")
    check("pool: 30 days selected", "One point per day." in t and pg.get_by_role("button", name="30 days").get_attribute("aria-pressed") == "true")
    # the lab history has a two-day stop: the hashrate line must touch the bottom of the chart
    pts = pg.locator("figure.chart polyline.line.s1").first.get_attribute("points").split()
    check("pool: a stop shows as zero", any(p.endswith(",100.00") for p in pts), f"{len(pts)} points")
    pg.screenshot(path="/tmp/ui-pool-month.png", full_page=True)

    # ---- miner page
    go("#miner")
    pg.select_option("#lookup-pool", POOL); pg.wait_for_timeout(600)
    pg.fill("#lookup-address", MINER); pg.get_by_role("button", name="Show").click(); pg.wait_for_timeout(1500)
    t = pg.inner_text("body")
    check("miner: 8 tiles", pg.locator(".tiles .tile").count() == 8, str(pg.locator(".tiles .tile").count()))
    check("miner: tables", all(x in t for x in ("Workers", "Payments received", "Payouts per day", "Balance changes")))
    pg.screenshot(path="/tmp/ui-miner-day.png", full_page=True)
    for label, note, shot in (("1 hour", "One point every 3 minutes.", "hour"), ("30 days", "One point per day.", "month")):
        pg.get_by_role("button", name=label).click(); pg.wait_for_timeout(1300); t = pg.inner_text("body")
        drawn = pg.locator("figure.chart svg.draw").count()
        check(f"miner: {label}", note in t and (drawn == 1 or "No measurement yet for this period." in t), str(drawn))
        if shot == "month": check("miner: one line per worker over 30 days", pg.locator("figure.chart .legend .key").count() >= 3, str(pg.locator("figure.chart .legend .key").count()))
        pg.screenshot(path=f"/tmp/ui-miner-{shot}.png", full_page=True)
    pg.reload(); pg.wait_for_timeout(1500)
    check("miner: period remembered after reload", pg.get_by_role("button", name="30 days").get_attribute("aria-pressed") == "true")

    # ---- calculator
    go("#calculator")
    pg.select_option("#calc-pool", POOL); pg.wait_for_timeout(600)
    pg.fill("#calc-rate", "100"); pg.select_option("#calc-unit", "4"); pg.fill("#calc-reward", "3.125"); pg.wait_for_timeout(300)
    shown = pg.locator(".tiles .tile .value").all_inner_texts()
    api = json.load(urllib.request.build_opener(urllib.request.ProxyHandler({})).open("http://127.0.0.1:4000/api/pools"))
    pool = next(x for x in api["pools"] if x["id"] == POOL)
    per_day = 100e12 * 86400 / (pool["networkStats"]["networkDifficulty"] * 2**32) * 3.125 * (1 - pool["poolFeePercent"] / 100)
    check("calculator: 4 results", len(shown) == 4, str(shown))
    digits = float("".join(c for c in shown[0] if c.isdigit() or c == ".")) if shown else 0
    check("calculator: per-day value is the formula's", per_day > 0 and abs(digits - per_day) / per_day < 1e-6, f"page {shown[0] if shown else ''} / calcul {per_day:.6g}")
    pg.screenshot(path="/tmp/ui-calc.png", full_page=True)
    print("calc tiles:", shown, "| expected per day:", per_day)

    # ---- one dark theme, and phone width
    light = b.new_context(viewport={"width": 1180, "height": 900}, ignore_https_errors=True, color_scheme="light")
    lp = light.new_page(); lp.goto(BASE + "/"); lp.wait_for_timeout(1000)
    check("dark for everyone: same ground with a light system theme", lp.evaluate("getComputedStyle(document.body).backgroundColor") == "rgb(15, 20, 25)", lp.evaluate("getComputedStyle(document.body).backgroundColor"))
    phone = b.new_context(viewport={"width": 390, "height": 844}, ignore_https_errors=True)
    pp = phone.new_page(); pp.goto(BASE + "/#bitcoin"); pp.wait_for_timeout(1500)
    check("phone: no horizontal overflow", pp.evaluate("document.documentElement.scrollWidth <= window.innerWidth + 1"),
          str(pp.evaluate("[document.documentElement.scrollWidth, window.innerWidth]")))
    pp.screenshot(path="/tmp/ui-pool-phone.png", full_page=True)
    pp.goto(BASE + "/"); pp.wait_for_timeout(1500)
    check("phone: home without horizontal overflow", pp.evaluate("document.documentElement.scrollWidth <= window.innerWidth + 1"),
          str(pp.evaluate("[document.documentElement.scrollWidth, window.innerWidth]")))
    pp.screenshot(path="/tmp/ui-home-phone.png", full_page=True)
    b.close()

check("no console error (the content security policy would show here)", not errors, "; ".join(errors[:3]))
for name, ok, detail in results:
    print(("OK   " if ok else "FAIL ") + name + ("" if ok else f"  [{detail}]"))
print(f"{sum(ok for _, ok, _ in results)}/{len(results)}")
