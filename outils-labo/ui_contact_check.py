"""Headless-browser check of the contact address: typed in « Réglages de la pool » of the
administration, shown in the footer of every page of the website.

Usage: ui_contact_check.py ADMIN SITE PASSWORD STATE_FILE SHOTS_DIR
The lab must have no contact address set; the state is left as it was found.
"""
import json, sys, urllib.request
from playwright.sync_api import sync_playwright

ADMIN, SITE, PASSWORD, STATE, SHOTS = [a.rstrip("/") if a.startswith("http") else a for a in sys.argv[1:6]]
EMAIL = "xtrapool@cmails.eu"
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
get = lambda url: json.load(opener.open(url, timeout=10))
state = lambda: json.load(open(STATE))
results, errors = [], []

def check(name, cond, detail=""):
    results.append((name, bool(cond), str(detail)[:400]))

FOOT = """() => { const c = document.getElementById('contact'), a = c.querySelector('a');
  return { hidden: c.hidden, shown: getComputedStyle(c).display !== 'none', text: c.textContent, href: a ? a.getAttribute('href') : null,
           tags: c.querySelectorAll('*').length, overflow: document.documentElement.scrollWidth > document.documentElement.clientWidth,
           inFooter: !!c.closest('footer') }; }"""

with sync_playwright() as p:
    b = p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--no-sandbox", "--no-proxy-server"])
    pg = b.new_context(viewport={"width": 1280, "height": 900}).new_page()
    pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    pg.on("pageerror", lambda e: errors.append(str(e)))
    text = lambda: pg.inner_text("main")
    submit = lambda selector: (pg.click(selector), pg.wait_for_load_state())

    def foot(page, route):
        page.goto(SITE + "/#" + route)
        page.reload()
        page.wait_for_function("() => !document.querySelector('main').textContent.includes('Loading')")
        page.wait_for_timeout(500)
        return page.evaluate(FOOT)

    def settings(value):
        pg.goto(ADMIN + "/admin/settings")
        pg.fill("[name=contact_email]", value)
        submit("form[action='/admin/preview'] button[type=submit]")

    before = state()
    check("no contact address at the start", "contactEmail" not in before, before)
    pg.goto(ADMIN + "/admin/login")
    pg.fill("input[type=password]", PASSWORD)
    submit("button[type=submit]")

    f = foot(pg, "")
    check("site without an address: nothing in the footer", f["hidden"] and not f["shown"] and f["text"] == "", f)

    for bad in ["xtrapool", "xtrapool@cmails", "x y@cmails.eu", "<b>x</b>@cmails.eu", "x@cmails.eu?subject=a"]:
        settings(bad)
        check("refused, nothing saved: " + bad, "Changement refusé" in text() and "Adresse e-mail de contact invalide" in text() and state() == before, text()[:200])

    settings("  " + EMAIL + " ")
    t = text()
    check("preview: the address is listed, no restart announced", "Adresse e-mail de contact du site" in t and EMAIL in t and "Aucun redémarrage nécessaire" in t and state() == before, t[:300])
    submit("form[action='/admin/apply'] button[type=submit]")
    t = text()
    check("applied without restarting Miningcore", "Changements appliqués" in t and "pas de redémarrage" in t, t[:300])
    check("state and site.json carry the address", state().get("contactEmail") == EMAIL and get(SITE + "/site.json").get("contactEmail") == EMAIL, state())
    pg.goto(ADMIN + "/admin/settings")
    check("settings page: the field is filled again", pg.input_value("[name=contact_email]") == EMAIL)
    pg.screenshot(path=SHOTS + "/contact-admin.png", full_page=True)

    coin = get(SITE + "/site.json")["coins"][0]["coin"]
    for route in ["", coin, "miner", "calculator", "api", "no-such-page"]:
        f = foot(pg, route)
        check("footer of page #" + route + ": address with a link to write", f["shown"] and f["inFooter"] and f["text"] == "Contact: " + EMAIL and f["href"] == "mailto:" + EMAIL and f["tags"] == 1, f)
    pg.goto(SITE + "/#")
    pg.reload(); pg.wait_for_timeout(800)
    pg.evaluate("() => window.scrollTo(0, document.body.scrollHeight)")
    pg.screenshot(path=SHOTS + "/contact-footer.png")
    phone = b.new_context(viewport={"width": 360, "height": 740}).new_page()
    f = foot(phone, "")
    check("360 px wide: shown, no horizontal scrolling", f["shown"] and not f["overflow"], f)
    phone.evaluate("() => window.scrollTo(0, document.body.scrollHeight)")
    phone.screenshot(path=SHOTS + "/contact-footer-phone.png")

    pg.goto(ADMIN + "/admin/?fixe=1")
    submit("form[action='/admin/preview'] button[type=submit]")
    check("dashboard form sent back untouched: the address stays", "Aucun changement" in text() and state().get("contactEmail") == EMAIL, text()[:200])

    settings("")
    submit("form[action='/admin/apply'] button[type=submit]")
    check("emptied: the state is the one of the start, site.json has no address", state() == before and "contactEmail" not in get(SITE + "/site.json"), state())
    f = foot(pg, "miner")
    check("emptied: the footer no longer shows it", f["hidden"] and not f["shown"], f)
    other = [e for e in errors if "status of 400" not in e and "status of 502" not in e and "status of 404" not in e]
    check("no error in the console of the browser, the content policy included", not other, other[:5])
    b.close()

failed = [r for r in results if not r[1]]
for name, ok, detail in results:
    print(("ok   " if ok else "FAIL ") + name + ("" if ok else "\n       " + detail))
print(f"{len(results) - len(failed)}/{len(results)} checks passed")
sys.exit(1 if failed else 0)
