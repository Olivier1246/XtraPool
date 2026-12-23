"""Headless-browser check of the news ticker of the website: the operator's message set
from the administration (« Réglages de la pool »), the payments suspended from the page
« Miningcore », the latest blocks on the home page, and the way the band moves.

Usage: ui_news_check.py base ADMIN SITE PASSWORD STATE_FILE SHOTS_DIR
       ui_news_check.py expect SITE ROUTE [--alert|--calm|--none] [TEXT ...] [--not TEXT ...]
  ADMIN       the administration service, for instance http://127.0.0.1:4120
  SITE        the website with its relays (lab: ext_lab_site.py, which sends the content
              policy of the real site), for instance http://127.0.0.1:8088
  PASSWORD    administrator password of the lab installation
  STATE_FILE  the administration's state file, read to see what was saved
  ROUTE       "" for the home page, or miner, calculator, a coin...
"base" needs every pool of the lab answering, its nodes with a peer, the payments running
and no message set; it leaves the state as it found it and lasts about two minutes.
"expect" reads the ticker once, after the lab was changed by hand (a pool stopped, the
payments suspended in the database...): each TEXT must be in it, each --not TEXT must not.
"""
import datetime, json, sys, urllib.request
from playwright.sync_api import sync_playwright

MODE = sys.argv[1]
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
get = lambda url: json.load(opener.open(url, timeout=10))
results, errors = [], []

def check(name, cond, detail=""):
    results.append((name, bool(cond), str(detail)[:400]))

def browser(p):
    return p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--no-sandbox", "--no-proxy-server"])

def watch(pg):
    pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    pg.on("pageerror", lambda e: errors.append(str(e)))

TICKER = """() => {
  const n = document.getElementById('news');
  const first = n.querySelector('ul:not(.again)');
  const belt = n.querySelector('.belt');
  const view = n.querySelector('.view');
  return {
    hidden: n.hidden, cls: n.className,
    items: first ? [...first.children].map((li) => ({ cls: li.className, text: li.textContent, href: li.querySelector('a') ? li.querySelector('a').getAttribute('href') : null, tags: li.querySelectorAll('*').length })) : [],
    again: n.querySelectorAll('ul.again').length,
    againHidden: [...n.querySelectorAll('ul.again')].every((u) => u.getAttribute('aria-hidden') === 'true' && [...u.querySelectorAll('a')].every((a) => a.tabIndex === -1)),
    wide: first ? first.scrollWidth : 0, box: view ? view.clientWidth : 0, height: n.getBoundingClientRect().height,
    animation: belt ? getComputedStyle(belt).animationName : '', state: belt ? getComputedStyle(belt).animationPlayState : '',
    duration: belt ? getComputedStyle(belt).animationDuration : '',
    x: belt ? new DOMMatrixReadOnly(getComputedStyle(belt).transform).m41 : 0,
  };
}"""

def ticker(pg, route):
    """The ticker of a page of the site, once the page has drawn itself."""
    pg.goto(SITE + "/#" + route)
    pg.reload()
    pg.wait_for_function("() => !document.querySelector('main').textContent.includes('Loading')")
    pg.wait_for_timeout(700)
    return pg.evaluate(TICKER)

texts = lambda t: [i["text"] for i in t["items"]]

if MODE == "expect":
    SITE, route = sys.argv[2].rstrip("/"), sys.argv[3]
    want, refuse, frame, bucket = [], [], None, None
    for arg in sys.argv[4:]:
        if arg in ("--alert", "--calm", "--none"):
            frame = arg
        elif arg == "--not":
            bucket = refuse
        else:
            (bucket if bucket is not None else want).append(arg)
    with sync_playwright() as p:
        b = browser(p)
        pg = b.new_context(viewport={"width": 1280, "height": 900}).new_page()
        t = ticker(pg, route)
        b.close()
    joined = " | ".join(texts(t))
    print("ticker:", "(hidden)" if t["hidden"] else joined, "| classes:", t["cls"])
    for text in want:
        check("says: " + text, not t["hidden"] and text in joined, joined)
    for text in refuse:
        check("does not say: " + text, text not in joined, joined)
    if frame == "--alert":
        check("red frame", "alert" in t["cls"].split(), t["cls"])
    if frame == "--calm":
        check("grey frame", not t["hidden"] and "alert" not in t["cls"].split(), t["cls"])
    if frame == "--none":
        check("no band at all", t["hidden"], joined)
else:
    ADMIN, SITE, PASSWORD, STATE, SHOTS = [a.rstrip("/") if a.startswith("http") else a for a in sys.argv[2:7]]
    state = lambda: json.load(open(STATE))
    with sync_playwright() as p:
        b = browser(p)
        ctx = b.new_context(viewport={"width": 1280, "height": 900})
        pg = ctx.new_page()
        watch(pg)
        text = lambda: pg.inner_text("main")
        submit = lambda selector: (pg.click(selector), pg.wait_for_load_state())

        def settings(on, message, level, until):
            pg.goto(ADMIN + "/admin/settings")
            pg.set_checked("[name=notice_on]", on)
            pg.fill("[name=notice_text]", message)
            pg.select_option("[name=notice_level]", level)
            pg.fill("[name=notice_until]", until)
            submit("form[action='/admin/preview'] button[type=submit]")

        def payments(reason):
            pg.goto(ADMIN + "/admin/miningcore")
            pg.fill("form[action='/admin/payments'] [name=reason]", reason)
            pg.fill("form[action='/admin/payments'] [name=password]", PASSWORD)
            submit("form[action='/admin/payments'] button[type=submit]")

        before = state()
        check("the state holds no message at the start", "notice" not in before, before)
        pg.goto(ADMIN + "/admin/login")
        pg.fill("input[type=password]", PASSWORD)
        submit("button[type=submit]")

        # ---- the site before anything is set
        t = ticker(pg, "")
        check("home: no alert at the start (every pool answers, payments run)", not any(i["cls"] in ("bad", "warn") for i in t["items"]), t)
        blocks = [i for i in t["items"] if i["href"]]
        check("home: the latest block of a coin is in the band, as a link to the page of the coin", bool(blocks) and all(i["href"].startswith("#") and " block " in i["text"] and " found " in i["text"] and " ago" in i["text"] for i in blocks), texts(t))
        check("home: one block per coin, six at most", len({i["href"] for i in blocks}) == len(blocks) <= 6, [i["href"] for i in blocks])
        check("home: grey frame without alert", "alert" not in t["cls"].split(), t["cls"])
        pg.screenshot(path=SHOTS + "/news-home-blocks.png")
        t = ticker(pg, "miner")
        check("another page: nothing to say, no band", t["hidden"] and not t["items"], t)

        # ---- refusals of the administration form
        future = (datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(days=2)).strftime("%d/%m/%Y %H:%M")
        past = (datetime.datetime.now(datetime.timezone.utc) - datetime.timedelta(hours=1)).strftime("%d/%m/%Y %H:%M")
        for label, args, word in [
            ("ticked without a text", (True, "", "info", ""), "le message est vide"),
            ("a date that does not exist", (True, "Hello", "info", "31/02/2027 09:00"), "date de fin illisible"),
            ("a date written another way", (True, "Hello", "info", "2027-02-01 09:00"), "date de fin illisible"),
            ("a date already past", (True, "Hello", "info", past), "déjà passée"),
        ]:
            settings(*args)
            check("refused, nothing saved: " + label, "Changement refusé" in text() and word in text() and state() == before, text()[:300])

        # ---- a message is set
        message = "Maintenance <b>24 Dec</b> at 08:00 UTC & about 10 minutes"
        settings(True, "  " + message + " ", "info", future)
        t1 = text()
        check("preview: the message is listed, no restart announced", "Bandeau du site" in t1 and message in t1 and "information" in t1 and "Aucun redémarrage nécessaire" in t1, t1[:400])
        check("preview: nothing is saved yet", state() == before)
        pg.screenshot(path=SHOTS + "/news-admin-preview.png", full_page=True)
        submit("form[action='/admin/apply'] button[type=submit]")
        t1 = text()
        check("applied without restarting Miningcore", "Changements appliqués" in t1 and "pas de redémarrage" in t1, t1[:300])
        saved = state().get("notice", {})
        check("the state keeps the message, its level and its date", saved.get("shown") is True and saved.get("text") == message and saved.get("level") == "info" and isinstance(saved.get("until"), int), saved)
        site = get(SITE + "/site.json")
        check("site.json carries the message", site.get("notice") == {"text": message, "level": "info", "until": saved.get("until")}, site.get("notice"))
        pg.goto(ADMIN + "/admin/settings")
        check("settings page: the fields are filled again and the message is said to be shown", pg.input_value("[name=notice_text]") == message and pg.input_value("[name=notice_until]") == future and pg.is_checked("[name=notice_on]") and "affiché sur le site" in text(), text()[:300])
        pg.screenshot(path=SHOTS + "/news-admin-settings.png", full_page=True)

        t = ticker(pg, "")
        notes = [i for i in t["items"] if i["cls"] == "note"]
        check("home: the message is in the band, as plain text (its < and & are not read as HTML)", len(notes) == 1 and notes[0]["text"] == message and notes[0]["tags"] == 1, notes)
        check("home: the message comes before the blocks", [i["cls"] for i in t["items"]][0] == "note" and all(i["href"] for i in t["items"][1:]), [i["cls"] for i in t["items"]])
        pg.screenshot(path=SHOTS + "/news-home-message.png")
        t = ticker(pg, "miner")
        check("another page: the message alone, without the blocks", not t["hidden"] and texts(t) == [message], texts(t))
        check("the band moves only when its text is wider than its box", ("run" in t["cls"].split()) == (t["wide"] > t["box"]) and (t["again"] == 1) == (t["wide"] > t["box"]), t)
        pg.screenshot(path=SHOTS + "/news-miner-message.png")

        # ---- the form of the dashboard (the list of coins) leaves the message alone
        pg.goto(ADMIN + "/admin/?fixe=1")
        submit("form[action='/admin/preview'] button[type=submit]")
        check("dashboard form sent back untouched: no change, the message stays", "Aucun changement" in text() and state().get("notice") == saved, text()[:200])

        # ---- a narrow window: the band moves, stops under the pointer
        phone = b.new_context(viewport={"width": 420, "height": 800})
        ph = phone.new_page()
        watch(ph)
        t = ticker(ph, "")
        check("narrow window: the band runs, with a second copy hidden from screen readers and from the keyboard", "run" in t["cls"].split() and t["again"] == 1 and t["againHidden"] and t["animation"] == "ticker" and t["state"] == "running", t)
        check("narrow window: its speed is one of the durations of the stylesheet", t["duration"] in ("15s", "20s", "30s", "40s", "60s", "80s", "120s") and any(c in t["cls"].split() for c in ("d15", "d20", "d30", "d60", "d80", "d120")) or t["duration"] == "40s", (t["duration"], t["cls"]))
        x1 = ph.evaluate(TICKER)["x"]; ph.wait_for_timeout(600); x2 = ph.evaluate(TICKER)["x"]
        check("narrow window: it moves to the left", x2 < x1, (x1, x2))
        ph.hover("#news .view")
        ph.wait_for_timeout(200)
        h1 = ph.evaluate(TICKER); ph.wait_for_timeout(600); h2 = ph.evaluate(TICKER)
        check("under the pointer it stops", h1["state"] == "paused" and h1["x"] == h2["x"], (h1["x"], h2["x"], h1["state"]))
        ph.mouse.move(5, 700)
        ph.focus("#news ul:not(.again) a")
        ph.wait_for_timeout(200)
        check("with the keyboard on one of its links it stops", ph.evaluate(TICKER)["state"] == "paused")
        ph.screenshot(path=SHOTS + "/news-phone.png")
        phone.close()

        # ---- a visitor who asked for less motion
        calm = b.new_context(viewport={"width": 420, "height": 800}, reduced_motion="reduce")
        cp = calm.new_page()
        watch(cp)
        t = ticker(cp, "")
        check("less motion: nothing moves, no second copy, everything on several lines", "still" in t["cls"].split() and "run" not in t["cls"].split() and t["again"] == 0 and t["animation"] == "none" and t["height"] > 60, t)
        box = cp.evaluate("() => [...document.querySelectorAll('#news li')].every((li) => { const r = li.getBoundingClientRect(), v = document.querySelector('#news .view').getBoundingClientRect(); return r.left >= v.left - 1 && r.right <= v.right + 1; })")
        check("less motion: every item is inside the box", box)
        cp.screenshot(path=SHOTS + "/news-less-motion.png")
        calm.close()

        # ---- the refresh of the page (30 s) does not start the band again
        ticker(pg, "")
        pg.evaluate("() => { window.__belt = document.querySelector('#news .belt'); }")
        with pg.expect_response(lambda r: r.url.endswith("/site.json"), timeout=45000):
            pass
        pg.wait_for_timeout(1500)
        check("after the refresh the band is the same one, not drawn again", pg.evaluate("() => window.__belt === document.querySelector('#news .belt') && window.__belt.isConnected"))

        # ---- as a warning, without a date
        settings(True, message, "warn", "")
        submit("form[action='/admin/apply'] button[type=submit]")
        site = get(SITE + "/site.json")
        check("warning without a date: site.json says so", site.get("notice") == {"text": message, "level": "warn", "until": None}, site.get("notice"))
        t = ticker(pg, "miner")
        check("warning: the message is yellow, the frame stays grey", [i["cls"] for i in t["items"]] == ["warn"] and "alert" not in t["cls"].split(), t)

        # ---- payments suspended from the page « Miningcore »
        payments("ui_news_check: pause")
        check("payments suspended from the administration", "Paiements suspendus" in text(), text()[:200])
        check("site.json says it at once", get(SITE + "/site.json").get("payoutsPaused") is True, get(SITE + "/site.json").get("payoutsPaused"))
        t = ticker(pg, "miner")
        paused = [i for i in t["items"] if i["text"].startswith("Payouts paused: ")]
        check("every page: the suspension is in the band, with the coins, before the message", len(paused) == 1 and paused[0]["cls"] == "warn" and "Balances keep being counted." in paused[0]["text"] and texts(t)[0] == paused[0]["text"] and texts(t)[1] == message, texts(t))
        pg.screenshot(path=SHOTS + "/news-paused.png")
        payments("ui_news_check: resume")
        check("payments resumed from the administration", "Paiements repris" in text(), text()[:200])
        check("site.json follows", get(SITE + "/site.json").get("payoutsPaused") is False)
        t = ticker(pg, "miner")
        check("the suspension left the band", texts(t) == [message], texts(t))

        # ---- unticked: kept in the administration, gone from the site
        settings(False, message, "warn", "")
        submit("form[action='/admin/apply'] button[type=submit]")
        kept = state().get("notice", {})
        check("unticked: the text is kept in the state, site.json no longer has it", kept.get("shown") is False and kept.get("text") == message and "notice" not in get(SITE + "/site.json"), kept)
        t = ticker(pg, "miner")
        check("unticked: no band on another page", t["hidden"], texts(t))
        pg.goto(ADMIN + "/admin/settings")
        check("unticked: the settings page still offers the text", pg.input_value("[name=notice_text]") == message and not pg.is_checked("[name=notice_on]"))

        # ---- emptied: back to the start
        settings(False, "", "info", "")
        submit("form[action='/admin/apply'] button[type=submit]")
        check("emptied and unticked: the state is the one of the start", state() == before, state())
        # The four refusals above answer 400, and a relay of the lab that is not started
        # answers 502: both are written in the console and are not errors of the pages.
        refusals = [e for e in errors if "status of 400" in e]
        other = [e for e in errors if "status of 400" not in e and "status of 502" not in e]
        check("no error in the console of the browser, the content policy included", not other and len(refusals) == 4, (len(refusals), other[:5]))
        b.close()

failed = [r for r in results if not r[1]]
for name, ok, detail in results:
    print(("ok   " if ok else "FAIL ") + name + ("" if ok else "\n       " + detail))
print(f"{len(results) - len(failed)}/{len(results)} checks passed")
sys.exit(1 if failed else 0)
