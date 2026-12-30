"""Headless-browser check of the list of coins of the home page: the button of every row
stays on screen whatever the width of the window, and nothing scrolls sideways on a
computer screen. To be run on real figures (replay_site.py): the lab has too few coins.

Usage: ui_coins_table_check.py SITE SHOTS_DIR"""
import sys
from playwright.sync_api import sync_playwright

SITE, SHOTS = sys.argv[1].rstrip("/"), sys.argv[2]
results = []

def check(name, cond, detail=""):
    results.append((name, bool(cond), str(detail)[:400]))

LOOK = """() => { const box = document.querySelector('.coins.scroll, .coins .scroll, .scroll'), r = box.getBoundingClientRect();
  const rows = [...box.querySelectorAll('tbody tr')];
  const out = rows.map((tr) => { const b = tr.querySelector('td:last-child a, td:last-child button'); if (!b) return null; const q = b.getBoundingClientRect(); return q.left >= r.left - 0.5 && q.right <= r.right + 0.5 && q.width > 20; });
  return { rows: rows.length, shown: out.filter((x) => x === true).length, inner: box.scrollWidth - box.clientWidth,
           page: document.documentElement.scrollWidth - document.documentElement.clientWidth,
           isCoins: box.classList.contains('coins') || !!box.closest('.coins') || !!box.querySelector('.coins') }; }"""

with sync_playwright() as p:
    b = p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--no-sandbox", "--no-proxy-server"])
    pg = b.new_page()
    for width in (1903, 1366, 1280, 1100, 800, 360):
        pg.set_viewport_size({"width": width, "height": 1000})
        pg.goto(SITE + "/#"); pg.reload(); pg.wait_for_timeout(1800)
        m = pg.evaluate(LOOK)
        check("%d px: the button of each of the %d rows is on screen" % (width, m["rows"]), m["isCoins"] and m["rows"] > 0 and m["shown"] == m["rows"], m)
        check("%d px: the page does not scroll sideways" % width, m["page"] <= 0, m)
        if width >= 1280:
            check("%d px: the list of coins does not scroll sideways" % width, m["inner"] <= 0, m)
        pg.screenshot(path=SHOTS + "/coins-%d.png" % width)
    b.close()

bad = [r for r in results if not r[1]]
for name, ok, detail in results:
    print(("ok   " if ok else "FAIL ") + name + ("" if ok else "  -> " + detail))
print("%d/%d" % (len(results) - len(bad), len(results)))
sys.exit(1 if bad else 0)
