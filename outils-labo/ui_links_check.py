"""Headless-browser check of the links of the coins: typed in « Réglages de la pool » of the
administration, shown under the title of each coin's page of the website.

Usage: ui_links_check.py ADMIN SITE PASSWORD STATE_FILE SHOTS_DIR
The lab needs Bitcoin and Bitcoin Cash served by Miningcore, Lataris and FIZZY declared
beside it, and no link applied yet. The links stay applied at the end: put the state file
back by hand to play it again.
"""
import json, sys, urllib.request
from playwright.sync_api import sync_playwright

ADMIN, SITE, PASSWORD, STATE, SHOTS = [a.rstrip("/") if a.startswith("http") else a for a in sys.argv[1:6]]
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
get = lambda url: json.load(opener.open(url, timeout=10))
state = lambda: json.load(open(STATE))
results, errors = [], []

def check(name, cond, detail=""):
    results.append((name, bool(cond), str(detail)[:500]))

LINKS = """() => [...document.querySelectorAll('main p.links a')].map((a) => ({ text: a.textContent, href: a.getAttribute('href'), rel: a.rel, target: a.target }))"""

with sync_playwright() as p:
    b = p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--no-sandbox", "--no-proxy-server"])
    pg = b.new_context(viewport={"width": 1280, "height": 900}).new_page()
    pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    pg.on("pageerror", lambda e: errors.append(str(e)))
    text = lambda: pg.inner_text("main")
    submit = lambda selector: (pg.click(selector), pg.wait_for_load_state())
    field = lambda f, key: "[name='link_%s_%s']" % (f, key)

    def links(page, route):
        page.goto(SITE + "/#" + route)
        page.reload()
        page.wait_for_function("() => !document.querySelector('main').textContent.includes('Loading')")
        page.wait_for_timeout(600)
        return page.evaluate(LINKS)

    before = state()
    check("no link applied at the start", "links" not in before, before.get("links"))
    pg.goto(ADMIN + "/admin/login")
    pg.fill("input[type=password]", PASSWORD)
    submit("button[type=submit]")

    check("site before: no link on a coin's page", links(pg, "bitcoin") == [] and links(pg, "fizzy") == [])

    pg.goto(ADMIN + "/admin/settings")
    offered = {k: [pg.input_value(field(f, k)) for f in "wes"] for k in ["bitcoin", "bitcoin-cash", "lataris", "fizzy"]}
    check("form: Bitcoin is offered what Miningcore's list gives", offered["bitcoin"] == ["https://www.bitcoin.org/", "https://www.blockchain.com/", "https://github.com/bitcoin/bitcoin"], offered["bitcoin"])
    check("form: a pool beside Miningcore is offered the repository of its miner, nothing else", offered["fizzy"] == ["", "", "https://github.com/brucebogue35-web/FIZZY"] and offered["lataris"] == ["", "", "https://github.com/lataris-network/lataris"], (offered["fizzy"], offered["lataris"]))
    check("form: what is only offered is marked, and said not to be on the site yet", text().count("proposé") >= 4 and "n'apparaissent sur le site qu'une fois ce formulaire appliqué" in text(), text()[-600:])
    check("offered is not published: site.json has no link", "links" not in get(SITE + "/site.json"))
    pg.screenshot(path=SHOTS + "/links-admin-offered.png", full_page=True)

    for bad, word in [("http://bitcoin.org/", "site du projet"), ("bitcoin.org", "site du projet"), ("https://bitcoin.org/a b", "site du projet"), ("javascript:alert(1)", "site du projet")]:
        pg.goto(ADMIN + "/admin/settings")
        pg.fill(field("w", "bitcoin"), bad)
        submit("form[action='/admin/preview'] button[type=submit]")
        check("refused, nothing saved: " + bad, "Changement refusé" in text() and "Liens de Bitcoin" in text() and word in text() and state() == before, text()[:300])

    pg.goto(ADMIN + "/admin/settings")
    pg.fill(field("e", "bitcoin"), "https://mempool.space/")
    for f in "wes":
        pg.fill(field(f, "bitcoin-cash"), "")
    pg.fill(field("w", "lataris"), "https://lataris.example.org/")
    pg.fill(field("s", "lataris"), "https://gitlab.com/example/lataris")
    submit("form[action='/admin/preview'] button[type=submit]")
    t = text()
    check("preview: one line per coin that gets links, no restart, nothing for the emptied coin", "Liens de Bitcoin : aucun lien → site du projet https://www.bitcoin.org/, explorateur https://mempool.space/, code source https://github.com/bitcoin/bitcoin" in t and "Liens de FIZZY" in t and "Liens de Lataris" in t and "Liens de Bitcoin Cash" not in t and "Aucun redémarrage nécessaire" in t and state() == before, t[:900])
    pg.screenshot(path=SHOTS + "/links-admin-preview.png", full_page=True)
    submit("form[action='/admin/apply'] button[type=submit]")
    t = text()
    check("applied without restarting Miningcore", "Changements appliqués" in t and "pas de redémarrage" in t, t[:300])
    saved = state().get("links", {})
    check("state: every listed coin has its answer, the emptied one included", saved.get("bitcoin") == {"website": "https://www.bitcoin.org/", "explorer": "https://mempool.space/", "source": "https://github.com/bitcoin/bitcoin"} and saved.get("bitcoin-cash") == {} and saved.get("fizzy") == {"source": "https://github.com/brucebogue35-web/FIZZY"}, saved)
    site = get(SITE + "/site.json").get("links", {})
    check("site.json: only the coins that have a link", sorted(site) == ["bitcoin", "fizzy", "lataris"] and site["bitcoin"] == saved["bitcoin"], site)
    pg.goto(ADMIN + "/admin/settings")
    check("form afterwards: the emptied coin stays empty and nothing is marked as offered", [pg.input_value(field(f, "bitcoin-cash")) for f in "wes"] == ["", "", ""] and "proposé" not in text() and pg.input_value(field("e", "bitcoin")) == "https://mempool.space/")

    got = links(pg, "bitcoin")
    check("site, Bitcoin: Website, Explorer and GitHub, opened in a new tab without referrer", [(l["text"], l["href"]) for l in got] == [("Website", "https://www.bitcoin.org/"), ("Explorer", "https://mempool.space/"), ("GitHub", "https://github.com/bitcoin/bitcoin")] and all(l["target"] == "_blank" and "noopener" in l["rel"] and "noreferrer" in l["rel"] for l in got), got)
    pg.screenshot(path=SHOTS + "/links-site-bitcoin.png")
    check("site, Bitcoin Cash: no link", links(pg, "bitcoin-cash") == [])
    got = links(pg, "fizzy")
    check("site, FIZZY: GitHub alone", [(l["text"], l["href"]) for l in got] == [("GitHub", "https://github.com/brucebogue35-web/FIZZY")], got)
    got = links(pg, "lataris")
    check("site, Lataris: a repository elsewhere than GitHub is called Source code", [(l["text"], l["href"]) for l in got] == [("Website", "https://lataris.example.org/"), ("Source code", "https://gitlab.com/example/lataris")], got)
    check("site, other pages: no links block", links(pg, "") == [] and links(pg, "miner") == [])
    phone = b.new_context(viewport={"width": 360, "height": 740}).new_page()
    links(phone, "bitcoin")
    check("360 px wide: no horizontal scrolling", phone.evaluate("() => document.documentElement.scrollWidth <= document.documentElement.clientWidth"))
    phone.screenshot(path=SHOTS + "/links-site-phone.png")

    pg.goto(ADMIN + "/admin/?fixe=1")
    submit("form[action='/admin/preview'] button[type=submit]")
    check("dashboard form sent back untouched: the links stay", "Aucun change" in text() and state().get("links") == saved, text()[:200])
    pg.goto(ADMIN + "/admin/settings")
    submit("form[action='/admin/preview'] button[type=submit]")
    check("settings form sent back untouched: no change", "Aucun changement" in text() and state().get("links") == saved, text()[:200])
    other = [e for e in errors if "status of 400" not in e and "status of 502" not in e and "status of 404" not in e]
    check("no error in the console of the browser, the content policy included", not other, other[:5])
    b.close()

failed = [r for r in results if not r[1]]
for name, ok, detail in results:
    print(("ok   " if ok else "FAIL ") + name + ("" if ok else "\n       " + detail))
print(f"{len(results) - len(failed)}/{len(results)} checks passed")
sys.exit(1 if failed else 0)
