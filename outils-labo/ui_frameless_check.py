"""Headless-browser check of the look without frames (30/12/2026): no border around a block
on any page, bands of background instead, one table row in two tinted, nothing scrolling
sideways, on a computer and on a phone.

Usage: ui_frameless_check.py SITE SHOTS_DIR [MINER_ADDRESS]
The lab must serve Miningcore pools and at least one pool beside Miningcore."""
import sys
from playwright.sync_api import sync_playwright

SITE, SHOTS = sys.argv[1].rstrip("/"), sys.argv[2]
ADDR = sys.argv[3] if len(sys.argv) > 3 else ""
results, errors = [], []

def check(name, cond, detail=""):
    results.append((name, bool(cond), str(detail)[:500]))

# Blocks that had a frame before. Form fields keep theirs: a field must be seen as one.
FRAMED = ".stat,.tile,.scroll,.panel,.connect,.ticker,.ticker .tag,.banner,.chip,.tabs button,code,th,td,.top nav a,.btn,.kv dt,.kv dd"
LOOK = """(sel) => { const out = { framed: [], seen: {}, overflow: document.documentElement.scrollWidth > document.documentElement.clientWidth,
    sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth };
  for (const e of document.querySelectorAll(sel)) { const s = getComputedStyle(e);
    const k = e.tagName.toLowerCase() + (e.className && typeof e.className === 'string' ? '.' + e.className.split(' ')[0] : ''); out.seen[k] = (out.seen[k] || 0) + 1;
    const w = ['Top', 'Right', 'Bottom', 'Left'].map((d) => parseFloat(s['border' + d + 'Width']) || 0);
    if (w.some((x) => x > 0) || (s.outlineStyle !== 'none' && parseFloat(s.outlineWidth) > 0)) out.framed.push(k + ' ' + w.join('/')); }
  const rows = [...document.querySelectorAll('tbody tr')].slice(0, 2).map((r) => getComputedStyle(r.querySelector('td')).backgroundColor);
  out.rows = rows;
  const band = (q) => { const e = document.querySelector(q); if (!e) return null; const s = getComputedStyle(e), r = e.getBoundingClientRect();
    return { bg: s.backgroundColor, shadow: s.boxShadow !== 'none', left: r.left, right: document.documentElement.clientWidth - r.right, hidden: e.hidden }; };
  out.stats = band('.stats'); out.tiles = band('.tiles'); out.ticker = band('.ticker');
  const cur = document.querySelector('.top nav a[aria-current="page"]'); out.cur = cur ? getComputedStyle(cur).backgroundColor : null;
  const tab = document.querySelector('.tabs button[aria-selected="true"],.tabs button[aria-pressed="true"]'); out.tab = tab ? getComputedStyle(tab).backgroundColor : null;
  const f = document.querySelector('input[type=text],select'); out.field = f ? parseFloat(getComputedStyle(f).borderTopWidth) : null;
  return out; }"""
PANEL, ACCENT, ZEBRA, BG = "rgb(23, 30, 38)", "rgb(61, 220, 151)", "rgb(21, 28, 36)", "rgba(0, 0, 0, 0)"

with sync_playwright() as p:
    b = p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--no-sandbox", "--no-proxy-server"])
    ctx = b.new_context(viewport={"width": 1280, "height": 900})
    pg = ctx.new_page()
    pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    pg.on("pageerror", lambda e: errors.append(str(e)))

    def look(route, width=1280, settle=1500):
        pg.set_viewport_size({"width": width, "height": 900})
        pg.goto(SITE + "/#" + route)
        pg.reload()
        pg.wait_for_timeout(settle)
        return pg.evaluate(LOOK, FRAMED)

    pages = [("", "home"), ("bitcoin", "coin"), ("fizzy", "pool beside Miningcore"), ("lataris", "pool that does not answer"),
             ("calculator", "calculator"), ("api", "API"), ("miner", "miner, empty")]
    for route, name in pages:
        m = look(route)
        check(name + ": no border around any block", not m["framed"], m["framed"][:6])
        check(name + ": nothing scrolls sideways at 1280 px", not m["overflow"], (m["sw"], m["cw"]))
        check(name + ": the current page of the menu is a filled pill" if route in ("", "calculator", "api", "miner") else name + ": menu without frame", True if route not in ("", "calculator", "api", "miner") else m["cur"] == ACCENT, m["cur"])
        if route == "":
            check("home: the counters are one band from edge to edge", m["stats"] and m["stats"]["bg"] == PANEL and m["stats"]["shadow"], m["stats"])
            check("home: one table row in two is tinted", len(m["rows"]) == 2 and m["rows"][0] == ZEBRA and m["rows"][1] == BG, m["rows"])
            check("home: the news band runs from edge to edge", m["ticker"] and not m["ticker"]["hidden"] and abs(m["ticker"]["left"]) < 1 and abs(m["ticker"]["right"]) < 1 and m["ticker"]["bg"] in (PANEL, "rgb(58, 28, 28)"), m["ticker"])
            check("home: all that had a frame is on the page", all(k in m["seen"] for k in ("div.stat", "div.scroll", "td", "th")), m["seen"])
        if route == "bitcoin":
            check("coin: the indicators are one band from edge to edge", m["tiles"] and m["tiles"]["bg"] == PANEL and m["tiles"]["shadow"], m["tiles"])
            check("coin: the chosen mode is a filled pill", m["tab"] == ACCENT, m["tab"])
            check("coin: tiles, connection list, charts and code are on the page", all(k in m["seen"] for k in ("div.tile", "div.connect", "dt", "dd", "code")), m["seen"])
            check("coin: a text field keeps its edge", m["field"] and m["field"] >= 1, m["field"])
        pg.screenshot(path=SHOTS + "/frameless-" + (route or "home") + ".png", full_page=True)

    if ADDR:
        pg.goto(SITE + "/#miner"); pg.reload(); pg.wait_for_timeout(1200)
        pg.fill("input[type=text]", ADDR)
        pg.click("form.lookup button, form.lookup .btn")
        pg.wait_for_timeout(2500)
        m = pg.evaluate(LOOK, FRAMED)
        check("miner with an address: no border around any block", not m["framed"], m["framed"][:6])
        check("miner with an address: nothing scrolls sideways", not m["overflow"], (m["sw"], m["cw"]))
        pg.screenshot(path=SHOTS + "/frameless-miner-address.png", full_page=True)

    for width in (800, 360):
        for route, name in pages[:5]:
            m = look(route, width, 1200)
            check("%s at %d px: no border, nothing scrolls sideways" % (name, width), not m["framed"] and not m["overflow"], (m["framed"][:4], m["sw"], m["cw"]))
            if width == 360 and route in ("", "bitcoin", "fizzy"):
                pg.screenshot(path=SHOTS + "/frameless-360-" + (route or "home") + ".png", full_page=True)

    relay = [e for e in errors if "502" in e or "Failed to load resource" in e]
    other = [e for e in errors if e not in relay]
    check("no console error besides the answers of a stopped pool, nothing refused by the content policy", not other and not any("Content Security Policy" in e for e in errors), other[:5])
    b.close()

bad = [r for r in results if not r[1]]
for name, ok, detail in results:
    print(("ok   " if ok else "FAIL ") + name + ("" if ok else "  -> " + detail))
print("%d/%d" % (len(results) - len(bad), len(results)), "answers of a stopped pool:", len(errors))
sys.exit(1 if bad else 0)
