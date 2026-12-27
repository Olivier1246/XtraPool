"""Headless-browser check of the picture above the header of the website (masthead.svg, the name of the site):
loaded under the site's content policy, centred, on every page, and narrower screens.

Usage: ui_masthead_check.py SITE SHOTS_DIR
Miningcore may be stopped: the picture does not depend on it. Answers 502 of the lab
relay are counted apart from the other console errors."""
import sys
from playwright.sync_api import sync_playwright

SITE, SHOTS = sys.argv[1].rstrip("/"), sys.argv[2]
results, errors = [], []

def check(name, cond, detail=""):
    results.append((name, bool(cond), str(detail)[:400]))

LOOK = """() => { const i = document.querySelector('.masthead img'), r = i.getBoundingClientRect(),
  h = document.querySelector('header.top').getBoundingClientRect(), w = document.documentElement.clientWidth;
  return { complete: i.complete, nw: i.naturalWidth, nh: i.naturalHeight, w: r.width, h: r.height, left: r.left, right: w - r.right,
           top: r.top, bottom: r.bottom, headerTop: h.top, alt: i.alt, href: i.closest('a').getAttribute('href'),
           overflow: document.documentElement.scrollWidth > w, count: document.querySelectorAll('.masthead img').length }; }"""

with sync_playwright() as p:
    b = p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--no-sandbox", "--no-proxy-server"])
    ctx = b.new_context(viewport={"width": 1280, "height": 900})
    pg = ctx.new_page()
    pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    pg.on("pageerror", lambda e: errors.append(str(e)))
    answers = {}
    pg.on("response", lambda r: answers.__setitem__(r.url.split("/")[-1], (r.status, r.headers.get("content-type", ""))) if r.url.endswith(".svg") else None)

    def look(route, width=1280):
        pg.set_viewport_size({"width": width, "height": 900})
        pg.goto(SITE + "/#" + route)
        pg.reload()
        pg.wait_for_function("() => document.querySelector('.masthead img').complete")
        pg.wait_for_timeout(700)
        return pg.evaluate(LOOK)

    m = look("")
    check("the file is served as an SVG picture", answers.get("masthead.svg", (0, ""))[0] == 200 and "image/svg+xml" in answers["masthead.svg"][1], answers)
    check("loaded: 468 by 60", m["complete"] and m["nw"] == 468 and m["nh"] == 60 and abs(m["w"] - 468) < 0.5 and abs(m["h"] - 60) < 0.5, m)
    check("centred", abs(m["left"] - m["right"]) <= 1, m)
    check("above the header, not over it", m["top"] >= 0 and m["bottom"] <= m["headerTop"], m)
    check("one picture, named, links to the home page", m["count"] == 1 and m["alt"] == "XtraPool.net" and m["href"] == "#", m)
    h = pg.evaluate("""() => { const n = document.querySelector('header.top nav').getBoundingClientRect(), w = document.documentElement.clientWidth;
      return { brand: !!document.getElementById('brand') || !!document.querySelector('.brand'), left: n.left, right: w - n.right,
               links: document.querySelectorAll('header.top nav a').length, title: document.title }; }""")
    check("the name is no longer written a second time in the header", not h["brand"], h)
    check("the menu is under the picture, centred, with its four links", h["links"] == 4 and abs(h["left"] - h["right"]) <= 1, h)
    check("the tab still carries the name of the pool", h["title"] == "XtraPool", h)
    pg.screenshot(path=SHOTS + "/masthead-1280.png")
    pg.locator(".masthead").screenshot(path=SHOTS + "/masthead-only.png")

    for route in ["miner", "calculator", "api", "nothing-here"]:
        m = look(route)
        check("page #" + route + ": picture there, centred", m["complete"] and m["nw"] == 468 and abs(m["left"] - m["right"]) <= 1, m)

    pg.goto(SITE + "/#miner")
    pg.wait_for_timeout(300)
    pg.click(".masthead a")
    pg.wait_for_timeout(500)
    check("a click on it goes to the home page", pg.evaluate("location.hash") in ("", "#"), pg.evaluate("location.hash"))

    for width in (800, 480, 360):
        m = look("", width)
        fits = m["w"] <= width and abs(m["w"] / m["h"] - 7.8) < 0.05 and not m["overflow"] and abs(m["left"] - m["right"]) <= 1
        check("%d px wide: fits, same proportions, no sideways scrolling" % width, fits and (m["w"] < 468 if width < 500 else abs(m["w"] - 468) < 0.5), m)
        pg.screenshot(path=SHOTS + "/masthead-%d.png" % width)

    relay = [e for e in errors if "502" in e or "Failed to load resource" in e]
    other = [e for e in errors if e not in relay]
    check("no console error besides the lab relay's answers, nothing refused by the content policy", not other and not any("Content Security Policy" in e for e in errors), other[:5])
    b.close()

bad = [r for r in results if not r[1]]
for name, ok, detail in results:
    print(("ok   " if ok else "FAIL ") + name + ("" if ok else "  -> " + detail))
print("%d/%d" % (len(results) - len(bad), len(results)), "relay answers:", len(errors))
sys.exit(1 if bad else 0)
