#!/usr/bin/env python3
"""Lab only: opens pages of the administration in headless Chrome, saves a capture of
each, and reports console errors and horizontal overflow.

    ADMIN_PASSWORD=... python3 ui_admin_shots.py WIDTH name=/path [name=/path ...]

ADMIN_URL (default http://127.0.0.1:4110/admin) and SHOTS_DIR (default /tmp/shots).
Example: ... 1320 dash=/?fixe=1 coins=/coins edit=/coins/edit?coin=zecnero core=/miningcore
"""
import asyncio
import os
import sys

from playwright.async_api import async_playwright

BASE = os.environ.get("ADMIN_URL", "http://127.0.0.1:4110/admin")
OUT = os.environ.get("SHOTS_DIR", "/tmp/shots")


async def main(width, pages):
    os.makedirs(OUT, exist_ok=True)
    async with async_playwright() as p:
        browser = await p.chromium.launch(args=["--no-proxy-server"])
        context = await browser.new_context(viewport={"width": width, "height": 900})
        page = await context.new_page()
        errors = []
        page.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
        await page.goto(BASE + "/login")
        await page.fill("input[name=password]", os.environ.get("ADMIN_PASSWORD", ""))
        await page.click("button[type=submit]")
        await page.wait_for_load_state()
        for name, path in pages:
            await page.goto(BASE + path)
            await page.wait_for_load_state()
            await page.screenshot(path=f"{OUT}/{name}.png", full_page=True)
            scroll = await page.evaluate("document.documentElement.scrollWidth")
            print(name, "|", await page.title(), "| scrollWidth", scroll, "viewport", width)
        print("console errors:", errors)
        await browser.close()


if __name__ == "__main__":
    asyncio.run(main(int(sys.argv[1]), [a.split("=", 1) for a in sys.argv[2:]]))
