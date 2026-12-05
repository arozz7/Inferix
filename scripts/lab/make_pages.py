"""Make five harmless test pages for document-reading models.

Usage: python make_pages.py <output folder>

The pages are drawn with Pillow's built-in font, so the same Pillow version gives the
same files every time. Each page also gets a `.expected.txt` listing text a correct
reading must contain.
"""

import random
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

WIDTH, HEIGHT = 1240, 1754  # A4 at 150 dpi
MARGIN = 100


def new_page() -> tuple[Image.Image, ImageDraw.ImageDraw]:
    """Return a blank white page and a drawing handle for it."""
    page = Image.new("RGB", (WIDTH, HEIGHT), "white")
    return page, ImageDraw.Draw(page)


def font(size: int) -> ImageFont.ImageFont:
    """Return the built-in font at the given size."""
    return ImageFont.load_default(size)


def page_table() -> tuple[Image.Image, list[str]]:
    """A heading and a four-row, three-column table."""
    page, draw = new_page()
    draw.text((MARGIN, MARGIN), "Quarterly Parts Report", fill="black", font=font(48))
    rows = [("Part", "Units", "Cost"), ("Bolt", "1200", "0.15"), ("Nut", "980", "0.08"),
            ("Washer", "2400", "0.03"), ("Bracket", "310", "1.90")]
    top = 260
    for r, row in enumerate(rows):
        for c, cell in enumerate(row):
            x = MARGIN + c * 320
            draw.rectangle((x, top + r * 70, x + 320, top + (r + 1) * 70), outline="black", width=2)
            draw.text((x + 16, top + r * 70 + 16), cell, fill="black", font=font(32))
    expected = ["Quarterly Parts Report"] + [cell for row in rows for cell in row]
    return page, expected


def page_formula() -> tuple[Image.Image, list[str]]:
    """A heading and three lines of plain-text mathematics."""
    page, draw = new_page()
    draw.text((MARGIN, MARGIN), "Notes on Energy", fill="black", font=font(48))
    lines = ["E = m * c^2", "F = G * m1 * m2 / r^2", "x = (-b + sqrt(b^2 - 4ac)) / 2a"]
    for i, line in enumerate(lines):
        draw.text((MARGIN, 260 + i * 120), line, fill="black", font=font(40))
    return page, ["Notes on Energy"] + lines


def page_code() -> tuple[Image.Image, list[str]]:
    """A heading and a short function, drawn with indentation."""
    page, draw = new_page()
    draw.text((MARGIN, MARGIN), "Example Function", fill="black", font=font(48))
    code = ["def total(prices):", "    result = 0", "    for p in prices:",
            "        result += p", "    return result"]
    draw.rectangle((MARGIN - 20, 240, WIDTH - MARGIN, 240 + len(code) * 56 + 40), outline="gray", width=2)
    for i, line in enumerate(code):
        draw.text((MARGIN, 260 + i * 56), line, fill="black", font=font(34))
    return page, ["Example Function", "def total(prices):", "return result"]


def page_columns() -> tuple[Image.Image, list[str]]:
    """Two columns of text, to test reading order."""
    page, draw = new_page()
    draw.text((MARGIN, MARGIN), "Two Column Layout", fill="black", font=font(48))
    left = ["LEFT-1 The river runs", "LEFT-2 past the old mill", "LEFT-3 and under the bridge."]
    right = ["RIGHT-1 In spring the", "RIGHT-2 water is high", "RIGHT-3 and very cold."]
    for i, (a, b) in enumerate(zip(left, right)):
        draw.text((MARGIN, 280 + i * 80), a, fill="black", font=font(32))
        draw.text((WIDTH // 2 + 40, 280 + i * 80), b, fill="black", font=font(32))
    return page, ["Two Column Layout"] + left + right


def page_scan() -> tuple[Image.Image, list[str]]:
    """Plain paragraphs, rotated a little, blurred and speckled like a poor scan."""
    page, draw = new_page()
    draw.text((MARGIN, MARGIN), "Meeting Minutes", fill="black", font=font(48))
    lines = ["Present: four members.", "The budget was approved.", "Next meeting: first Monday."]
    for i, line in enumerate(lines):
        draw.text((MARGIN, 280 + i * 80), line, fill="black", font=font(34))
    page = page.rotate(1.5, fillcolor="white").filter(ImageFilter.GaussianBlur(1.1))
    rng = random.Random(7)
    pixels = page.load()
    for _ in range(4000):
        x, y = rng.randrange(WIDTH), rng.randrange(HEIGHT)
        pixels[x, y] = (90, 90, 90)
    return page, ["Meeting Minutes"] + lines


PAGES = {"1-table": page_table, "2-formula": page_formula, "3-code": page_code,
         "4-columns": page_columns, "5-scan": page_scan}


def main(out: Path) -> None:
    """Write every page as a PNG with its expected-text file."""
    out.mkdir(parents=True, exist_ok=True)
    for name, make in PAGES.items():
        page, expected = make()
        page.save(out / f"{name}.png")
        (out / f"{name}.expected.txt").write_text("\n".join(expected) + "\n", encoding="utf-8")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    main(Path(sys.argv[1]))
