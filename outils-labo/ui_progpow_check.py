"""Headless-browser check of the public site for a progpow-family coin (Ravencoin).

Usage: ui_progpow_check.py BASE_URL MINER_ADDRESS
Expects the lab pools rvn-solo and rvn-pplns with some shares from that address on rvn-pplns.
"""
import json, sys, urllib.request
from playwright.sync_api import sync_playwright
BASE, MINER = sys.argv[1], sys.argv[2]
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
    check("home: Ravencoin card", "Ravencoin" in t and "KawPow" in t)
    t = go("#ravencoin")
    check("coin page: tabs, 8 tiles, 3 charts", pg.get_by_role("tab", name="PPLNS").count() == 1 and pg.locator(".tiles .tile").count() == 8 and pg.locator("figure.chart").count() == 3)
    check("coin page: solo is not direct", "Solo direct" not in t and "stratum+tcp://" in t and "VOTRE_ADRESSE_RVN" in t, t[t.find("Se connecter"):][:300])
    pg.get_by_role("tab", name="PPLNS").click(); pg.wait_for_timeout(1200); t = pg.inner_text("body")
    check("coin page: PPLNS port and blocks", ":3162" in t and "Derniers blocs" in t and "Aucun bloc trouvé" not in t)
    pg.screenshot(path="/tmp/rvn-pool.png", full_page=True)
    go("#mineur")
    pg.select_option("#lookup-pool", "rvn-pplns"); pg.fill("#lookup-address", MINER); pg.get_by_role("button", name="Afficher").click(); pg.wait_for_timeout(1500)
    t = pg.inner_text("body")
    check("miner page: found, 8 tiles, RVN amounts", pg.locator(".tiles .tile").count() == 8 and "RVN" in t and "Aucune activité" not in t)
    pg.screenshot(path="/tmp/rvn-miner.png", full_page=True)
    go("#calculateur")
    pg.select_option("#calc-pool", "rvn-pplns"); pg.wait_for_timeout(500)
    pg.fill("#calc-rate", "6"); pg.select_option("#calc-unit", "0"); pg.fill("#calc-reward", "2500"); pg.wait_for_timeout(300)
    shown = pg.locator(".tiles .tile .value").all_inner_texts(); t = pg.inner_text("body")
    api = json.load(urllib.request.build_opener(urllib.request.ProxyHandler({})).open("http://127.0.0.1:4000/api/pools"))
    pool = next(x for x in api["pools"] if x["id"] == "rvn-pplns")
    per_day = 6 * 86400 / (pool["networkStats"]["networkDifficulty"] * 2**32) * 2500 * (1 - pool["poolFeePercent"] / 100)
    digits = float("".join(c for c in shown[0].replace(",", ".") if c.isdigit() or c == ".")) if shown else 0
    check("calculator: Bitcoin-style formula (difficulty x 2^32 hashes)", per_day > 0 and abs(digits - per_day) / per_day < 1e-3, f"page {shown[:1]} / calcul {per_day}")
    pg.screenshot(path="/tmp/rvn-calc.png", full_page=True)
    b.close()
check("no console error", not errors, "; ".join(errors[:3]))
for name, ok, detail in results: print(("OK   " if ok else "FAIL ") + name + ("" if ok else f"  [{detail}]"))
print(f"{sum(ok for _, ok, _ in results)}/{len(results)}")
