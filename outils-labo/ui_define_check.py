"""Headless-browser check of the "define a coin" pages of the administration, and of the
public site for a coin defined that way.

Usage: ui_define_check.py BASE_URL
Lab password in LAB_ADMIN_PASSWORD. Expects the lab state: coin "labcoin" defined from
the Bitcoin model and mined by lab-solo and lab-pplns, with blocks and payments.
"""
import json, os, sys, urllib.request
from playwright.sync_api import sync_playwright
BASE = sys.argv[1]
HOST = BASE.split("//")[1].split("/")[0]
results, errors = [], []
def check(name, cond, detail=""): results.append((name, bool(cond), detail))
with sync_playwright() as p:
    b = p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--no-sandbox", "--no-proxy-server", f"--host-resolver-rules=MAP {HOST} 127.0.0.1"])
    pg = b.new_context(viewport={"width": 1180, "height": 900}, ignore_https_errors=True).new_page()
    pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    pg.on("pageerror", lambda e: errors.append(str(e)))
    pg.goto(BASE + "/admin/login"); pg.fill("input[name=password]", os.environ["LAB_ADMIN_PASSWORD"]); pg.click("button[type=submit]"); pg.wait_for_timeout(600)
    t = pg.inner_text("body")
    check("dashboard: link, defined coins listed", pg.get_by_role("link", name="Définir une monnaie").count() == 1 and "Labcoin" in t)
    pg.get_by_role("link", name="Définir une monnaie").click(); pg.wait_for_timeout(500); t = pg.inner_text("body")
    check("define: list of defined coins and why they cannot be deleted", "Labcoin (LAB) — labcoin" in t and "Minée par lab-solo, lab-pplns" in t)
    check("define: models are the Bitcoin-family coins only", pg.locator("select[name=model] option").count() == 150 and pg.locator("select[name=model] option[value=monero]").count() == 0)
    pg.screenshot(path="/tmp/define-1.png", full_page=True)
    pg.select_option("select[name=model]", "litecoin"); pg.get_by_role("button", name="Continuer").click(); pg.wait_for_timeout(500); t = pg.inner_text("body")
    check("form: settings copied from the model are shown as written", '{"hash":"scrypt","args":[1024,1]}' in t and "hasMWEB" in t and "shareMultiplier" in t)
    check("form: multiplier prefilled from the model", pg.input_value("input[name=share_multiplier]") == "65536")
    check("form: algorithms offered, odocrypt excluded", pg.locator("select[name=algorithm] option").count() == 49 and pg.locator("select[name=algorithm] option[value=odocrypt]").count() == 0 and pg.locator("select[name=algorithm] option[value=quark]").count() == 1)
    pg.locator("details").nth(1).locator("summary").click(); pg.wait_for_timeout(200)
    pg.screenshot(path="/tmp/define-2.png", full_page=True)
    # A refused form comes back with what was typed.
    pg.fill("input[name=id]", "testcoin"); pg.fill("input[name=name]", "Test <b>coin</b>"); pg.fill("input[name=symbol]", "ltc")
    pg.select_option("select[name=algorithm]", "x15"); pg.select_option("select[name=block_hash]", "pow")
    pg.get_by_role("button", name="Enregistrer la définition").click(); pg.wait_for_timeout(500); t = pg.inner_text("body")
    check("refusal: message, typed values kept, markup shown as text",
          "Le symbole « LTC » est celui d'une monnaie de la liste de Miningcore (litecoin)" in t and pg.input_value("input[name=id]") == "testcoin"
          and pg.input_value("input[name=name]") == "Test <b>coin</b>" and pg.input_value("select[name=algorithm]") == "x15" and pg.input_value("select[name=block_hash]") == "pow")
    # Saved, listed, offered by "add a coin", then deleted.
    pg.fill("input[name=symbol]", "tst"); pg.get_by_role("button", name="Enregistrer la définition").click(); pg.wait_for_timeout(600); t = pg.inner_text("body")
    check("saved: confirmation and row, name escaped", "Monnaie définie : Test <b>coin</b> (TST) — testcoin" in t and pg.locator("td b").count() == 0)
    row = pg.locator("tr", has_text="testcoin")
    check("saved: algorithm, block identifier and multiplier of the row", "x15" in row.inner_text() and "65536" in row.inner_text(), row.inner_text())
    pg.screenshot(path="/tmp/define-3.png", full_page=True)
    pg.get_by_role("link", name="L'ajouter maintenant").click(); pg.wait_for_timeout(500); t = pg.inner_text("body")
    check("add a coin: opens on the defined coin", "Test <b>coin</b> (TST) — testcoin" in t and "Nœud de la monnaie" in t)
    pg.goto(BASE + "/admin/coins/new"); pg.wait_for_timeout(400)
    check("add a coin: defined coins come first, in their own group", pg.locator("optgroup").first.get_attribute("label") == "Monnaies définies ici" and pg.locator("optgroup").first.locator("option").count() == 1)
    pg.goto(BASE + "/admin/coins/define"); pg.wait_for_timeout(400)
    pg.locator("tr", has_text="testcoin").get_by_role("button", name="Supprimer la définition").click(); pg.wait_for_timeout(500); t = pg.inner_text("body")
    check("deleted: gone from the list", "testcoin" not in t and "Labcoin" in t)
    # Public site.
    t = (pg.goto(BASE + "/"), pg.wait_for_timeout(1500), pg.inner_text("body"))[2]
    check("site: card of the defined coin", "Labcoin" in t and "Sha256D" in t)
    pg.goto(BASE + "/#labcoin"); pg.wait_for_timeout(1500); t = pg.inner_text("body")
    check("site: coin page with tabs, 8 tiles, 3 charts, blocks", pg.get_by_role("tab", name="PPLNS").count() == 1 and pg.locator(".tiles .tile").count() == 8 and pg.locator("figure.chart").count() == 3 and "Aucun bloc trouvé" not in t and "LAB" in t)
    links = [a.get_attribute("href") for a in pg.locator("a[href^='https://labcoin.example/']").all()]
    # The site only links payments; the block link of the definition is read from the API.
    api = json.load(urllib.request.build_opener(urllib.request.ProxyHandler({})).open("http://127.0.0.1:4000/api/pools/lab-solo/blocks"))
    check("site: transaction link of the definition", any(l.startswith("https://labcoin.example/tx/") for l in links), str(links[:3]))
    check("API: block link of the definition", bool(api) and all(x["infoLink"] == "https://labcoin.example/block/" + x["hash"] for x in api), str(api[:1]))
    pg.screenshot(path="/tmp/define-site.png", full_page=True)
    b.close()
ok = True
for name, good, detail in results:
    ok &= good
    print(("OK   " if good else "FAIL ") + name + ("" if good or not detail else "  -> " + str(detail)[:400]))
print(f"{sum(g for _, g, _ in results)}/{len(results)} ; erreurs de console : {len(errors)}", errors[:3])
sys.exit(0 if ok and not errors else 1)
