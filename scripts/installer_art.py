#!/usr/bin/env python3
"""Renders the setup wizard's pictures from `apps/desktop/installer/art/art.html` into PNGs next to it.

Sizes follow Inno Setup's image areas at 100%, 150% and 200% scaling; Setup picks the closest one.
Needs Playwright for Python (`pip install playwright`, `playwright install chromium`).
"""

from pathlib import Path

from playwright.sync_api import sync_playwright

ART = Path(__file__).resolve().parent.parent / "apps" / "desktop" / "installer" / "art"

# kind: (CSS size at 100%, pixel widths)
PICTURES = {
    "sidebar": ((202, 386), (202, 336, 430)),
    "back": ((596, 432), (596, 994, 1272)),
    "small": ((58, 58), (58, 97, 124)),
}


def main() -> None:
    page_url = (ART / "art.html").as_uri()
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch()
        for kind, ((width, height), widths) in PICTURES.items():
            for pixels in widths:
                scale = pixels / width
                page = browser.new_page(viewport={"width": width, "height": height}, device_scale_factor=scale)
                page.goto(f"{page_url}?kind={kind}")
                page.evaluate("document.fonts.ready")
                page.wait_for_timeout(150)
                out = ART / f"{kind}-{pixels}.png"
                page.screenshot(path=str(out), omit_background=kind == "small")
                page.close()
                print(out.name)
        browser.close()


if __name__ == "__main__":
    main()
