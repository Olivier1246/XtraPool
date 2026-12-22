"""Headless-browser check of the administration pages for the pools that run beside
Miningcore (Lataris, FIZZY): the dashboard's list, the page of each pool, what the website
and the public API make of the operator's choices, the ports table of the node accesses,
and the refusal of a mining port that belongs to one of those pools.

Usage: ui_admin_external_check.py ADMIN SITE PASSWORD STATE_FILE SHOTS_DIR COIN
  ADMIN       the administration service, for instance http://127.0.0.1:4120
  SITE        the website with its relays and the public API (lab: ext_lab_site.py),
              for instance http://127.0.0.1:8088
  PASSWORD    administrator password of the lab installation
  STATE_FILE  the administration's state file, read to see what was saved
  COIN        a coin of Miningcore added from the page, whose mining port is tried on 3341
The lab must list "lataris" (port 3341) and "fizzy" (port 3343) in external.json, both
answering. The check leaves the state as it found it. It waits for the public API to read
its sources again (one minute) twice.
"""
import json, sys, time, urllib.request
from playwright.sync_api import sync_playwright

ADMIN, SITE, PASSWORD, STATE, SHOTS, COIN = [a.rstrip("/") if a.startswith("http") else a for a in sys.argv[1:7]]
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
get = lambda url: json.load(opener.open(url, timeout=10))
state = lambda: json.load(open(STATE))
results, errors = [], []

def check(name, cond, detail=""):
    results.append((name, bool(cond), str(detail)[:300]))

def api_ids():
    return [c["id"] for c in get(SITE + "/api/v1/pools")["coins"]]

def wait_api(cond, seconds=80):
    """The public API reads its sources once a minute."""
    end = time.time() + seconds
    while time.time() < end:
        try:
            if cond():
                return True
        except Exception:
            pass
        time.sleep(3)
    return False

with sync_playwright() as p:
    b = p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--no-sandbox", "--no-proxy-server"])
    ctx = b.new_context(viewport={"width": 1280, "height": 1000})
    pg = ctx.new_page()
    pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    pg.on("pageerror", lambda e: errors.append(str(e)))
    text = lambda: pg.inner_text("main")
    submit = lambda selector: (pg.click(selector), pg.wait_for_load_state())

    before = state()
    check("the state holds no choice for those pools at the start", "external" not in before, before)

    pg.goto(ADMIN + "/admin/login")
    pg.fill("input[type=password]", PASSWORD)
    submit("button[type=submit]")

    # ---- dashboard
    pg.goto(ADMIN + "/admin/?fixe=1")
    rows = {" ".join(r.locator("th").inner_text().split()): r for r in pg.locator("section table").first.locator("tbody tr").all()}
    names = list(rows)
    check("dashboard: Lataris and FIZZY are in the list of coins, after Miningcore's", [n for n in names if "Lataris" in n or "FIZZY" in n] == names[-2:] and len(names) > 2, names)
    ltr = next(r for n, r in rows.items() if "Lataris" in n)
    fzy = next(r for n, r in rows.items() if "FIZZY" in n)
    check("dashboard: both are marked as beside Miningcore", "à côté de Miningcore" in ltr.inner_text() and "à côté de Miningcore" in fzy.inner_text())
    check("dashboard: Lataris answers, with a height", "La pool répond" in ltr.inner_text() and "hauteur" in ltr.inner_text(), ltr.inner_text())
    check("dashboard: FIZZY shows its power by algorithm and what is owed", "RandomX" in fzy.inner_text() and "FZY" in fzy.inner_text() and "en attente" in fzy.inner_text(), fzy.inner_text())
    check("dashboard: what is owed for Lataris is said to be read elsewhere", "se lit dans le conteneur" in ltr.inner_text(), ltr.inner_text())
    check("dashboard: both boxes are ticked", ltr.locator("input[type=checkbox]").is_checked() and fzy.locator("input[type=checkbox]").is_checked())
    check("dashboard: the miners tile counts those of the pools beside Miningcore", "sur les pools à côté de Miningcore" in text())
    pg.screenshot(path=SHOTS + "/ext-dashboard.png", full_page=True)

    # ---- page of Lataris
    pg.goto(ADMIN + "/admin/external/lataris")
    t = text()
    check("Lataris page: figures of the pool, of the network and of the payments", all(w in t for w in ["Port des mineurs", "3341", "Frais de la pool", "Parts acceptées", "Hauteur", "Journal des paiements", "Se règle ailleurs"]), t[:400])
    check("Lataris page: the services of this server are listed, read only", "lataris-pool.service" in t and "xtrapool-ltr.service" in t and "ni les arrêter ni les redémarrer" in t)
    check("Lataris page: the form shows the installer's values", pg.input_value("[name=payout_every]") == "once a day" and pg.input_value("[name=min_payout]") == "10" and pg.input_value("[name=maturity_blocks]") == "1000")
    check("Lataris page: the menu marks « Monnaies »", pg.locator("nav a[aria-current=page]").inner_text() == "Monnaies")
    pg.screenshot(path=SHOTS + "/ext-lataris.png", full_page=True)
    submit("form[action='/admin/external/lataris'] button[type=submit]")
    check("Lataris page sent back untouched: no change, nothing saved", "Aucun changement" in text() and state() == before, text()[:200])

    pg.goto(ADMIN + "/admin/external/lataris")
    pg.fill("[name=payout_every]", "Once A Day")
    submit("form[action='/admin/external/lataris'] button[type=submit]")
    check("an announced rhythm with capitals is refused, nothing saved", "Changement refusé" in text() and state() == before, text()[:200])

    pg.goto(ADMIN + "/admin/external/lataris")
    pg.fill("[name=payout_every]", "twice a day")
    pg.fill("[name=min_payout]", "12,5")
    pg.fill("[name=maturity_blocks]", "1 200")
    submit("form[action='/admin/external/lataris'] button[type=submit]")
    saved = state().get("external", {})
    check("changed values are applied without restarting Miningcore", "Changements appliqués" in text() and "pas été redémarré" in text(), text()[:300])
    check("the state keeps the three values", saved == {"lataris": {"shown": True, "payoutEvery": "twice a day", "minPayout": 12.5, "maturityBlocks": 1200}}, saved)
    site_json = get(SITE + "/site.json")
    check("site.json carries the choice", site_json.get("external") == saved, site_json.get("external"))
    pg.goto(SITE + "/#lataris")
    pg.wait_for_selector("text=Lataris")
    pg.wait_for_timeout(1500)
    body = pg.inner_text("body")
    check("website: the Lataris page announces the chosen values", "twice a day" in body and "12.5 LTR" in body and "1200" in body.replace(",", "").replace("\u202f", ""), [l for l in body.split("\n") if "ayment" in l or "ayout" in l or "atur" in l][:6])
    pg.screenshot(path=SHOTS + "/ext-site-lataris.png", full_page=True)
    check("public API: the Lataris document follows within a minute", wait_api(lambda: get(SITE + "/api/v1/pool/ltr")["pool"].get("min_payout") == 12.5), get(SITE + "/api/v1/pool/ltr")["pool"])

    # ---- hide FIZZY from the dashboard
    pg.goto(ADMIN + "/admin/?fixe=1")
    pg.locator("input[name=ext_fizzy]").uncheck()
    submit("text=Vérifier les changements")
    t = text()
    check("preview: the change is named, and no restart is needed", "FIZZY" in t and "masquée sur le site" in t and "Aucun redémarrage nécessaire" in t, t[:400])
    submit("form[action='/admin/apply'] button[type=submit]")
    check("apply: done, Miningcore not restarted", "Changements appliqués" in text() and "pas de redémarrage" in text(), text()[:400])
    check("the state says FIZZY is hidden and keeps Lataris' values", state().get("external", {}).get("fizzy") == {"shown": False} and state()["external"].get("lataris") == saved["lataris"], state().get("external"))
    pg.goto(ADMIN + "/admin/?fixe=1")
    row = pg.locator("tr", has=pg.locator("input[name=ext_fizzy]"))
    check("dashboard: FIZZY is still listed with its figures, box unticked", not row.locator("input[type=checkbox]").is_checked() and "Le relais répond" in row.inner_text(), row.inner_text())
    pg.goto(ADMIN + "/admin/external/fizzy")
    t = text()
    check("FIZZY page: says hidden, figures still read", "Masquée" in t and "Puissance RandomX" in t and "Déjà payé" in t and not pg.locator("[name=shown]").is_checked(), t[:300])
    check("FIZZY page: no announced values to set", pg.locator("[name=min_payout]").count() == 0 and "publie elle-même" in t)
    pg.screenshot(path=SHOTS + "/ext-fizzy.png", full_page=True)
    pg.goto(SITE + "/")
    pg.wait_for_selector("text=Lataris")
    pg.wait_for_timeout(1500)
    home = pg.inner_text("body")
    check("website: FIZZY is gone from the home page, Lataris stays", "FIZZY" not in home and "Lataris" in home, home[:300])
    pg.goto(SITE + "/#fizzy")
    pg.wait_for_timeout(1500)
    check("website: the address of the hidden pool shows no pool page", "FIZZYHASH" not in pg.inner_text("body"), pg.inner_text("body")[:200])
    check("public API: FIZZY leaves the list within a minute, Lataris stays", wait_api(lambda: "ltr" in api_ids() and not [i for i in api_ids() if i.startswith("fzy")]), api_ids())
    check("the FIZZY pool itself still answers on its relay", get(SITE + "/fizzy/stats").get("name") == "FIZZY pool")

    # ---- a form that does not list those pools leaves the choice alone
    pg.goto(ADMIN + "/admin/settings")
    submit("form[action='/admin/preview'] button[type=submit]")
    check("pool settings sent back untouched: FIZZY stays hidden", "Aucun changement" in text() and state()["external"].get("fizzy") == {"shown": False}, text()[:200])

    # ---- ports
    pg.goto(ADMIN + "/admin/nodes")
    t = text()
    check("node accesses: the table of the pools beside Miningcore, for information", all(w in t for w in ["Pools à côté de Miningcore", "rien ne se modifie ici", "3341", "3343", "statistiques de ltr-pool", "relais vers la pool", "API publique", "Ports réservés à ces pools : 3341, 3343"]), t[-900:])
    check("node accesses: each address says whether it answers", t.count("répond") >= 5 and "ne répond pas" not in t.split("Pools à côté de Miningcore")[1], t.split("Pools à côté de Miningcore")[1][:500])
    pg.locator("section", has_text="Pools à côté de Miningcore").last.screenshot(path=SHOTS + "/ext-nodes.png")
    for port, owner in (("3341", "Lataris"), ("3343", "FIZZY")):
        pg.goto(ADMIN + "/admin/coins/edit?coin=" + COIN)
        field = pg.locator("input[name^=port_]").first
        was = field.input_value()
        field.fill(port)
        submit("form[action^='/admin/coins/edit'] button[type=submit]")
        t = text()
        check("a mining port of %s (%s) is refused for a coin of Miningcore" % (owner, port), ("celui de la pool " + owner) in t and "Rien n'a été changé" in t, t[:300])
        pg.goto(ADMIN + "/admin/coins/edit?coin=" + COIN)
        check("  and the coin keeps its port", pg.locator("input[name^=port_]").first.input_value() == was)

    # ---- back to the start, from the pages
    pg.goto(ADMIN + "/admin/external/fizzy")
    pg.locator("[name=shown]").check()
    submit("form[action='/admin/external/fizzy'] button[type=submit]")
    check("FIZZY shown again from its page", "Changements appliqués" in text() and "fizzy" not in state().get("external", {}), state().get("external"))
    pg.goto(ADMIN + "/admin/external/lataris")
    for name in ("payout_every", "min_payout", "maturity_blocks"):
        pg.fill("[name=%s]" % name, "")
    submit("form[action='/admin/external/lataris'] button[type=submit]")
    check("emptied fields go back to the installer's values: the state is as at the start", state() == before, state())
    pg.goto(ADMIN + "/admin/external/lataris")
    check("  and the form shows them again", pg.input_value("[name=min_payout]") == "10" and pg.input_value("[name=payout_every]") == "once a day")
    check("public API: both pools are back within a minute, with the installer's minimum", wait_api(lambda: [i for i in api_ids() if i.startswith("fzy")] and get(SITE + "/api/v1/pool/ltr")["pool"].get("min_payout") == 10), api_ids())

    # ---- unknown pool, narrow screen
    answer = pg.goto(ADMIN + "/admin/external/nope")
    check("an unknown pool: 404, said plainly", answer.status == 404 and "Pool inconnue" in text())
    narrow = ctx.new_page()
    narrow.set_viewport_size({"width": 390, "height": 844})
    narrow.goto(ADMIN + "/admin/external/fizzy")
    check("390 px wide: the page does not scroll sideways", narrow.evaluate("document.documentElement.scrollWidth <= window.innerWidth + 1"), narrow.evaluate("document.documentElement.scrollWidth"))
    narrow.screenshot(path=SHOTS + "/ext-fizzy-390.png", full_page=True)
    b.close()

# The refusals asked for above (one announced value, two ports, one unknown pool) are
# answered 400 or 404, which the browser reports as a resource that failed to load.
expected = [e for e in errors if "status of 400" in e or "status of 404" in e]
check("the four refusals are the only failed loads", len(expected) == 4, expected)
check("no other error in the browser console", len(errors) == len(expected), [e for e in errors if e not in expected][:5])
failed = [r for r in results if not r[1]]
for name, ok, detail in results:
    print(("ok    " if ok else "FAIL  ") + name + ("" if ok else "  -> " + detail))
print("%d checks, %d failed" % (len(results), len(failed)))
sys.exit(1 if failed else 0)
