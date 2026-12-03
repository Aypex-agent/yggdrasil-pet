"""A labelled contact sheet for picking among candidates."""
from __future__ import annotations

import math
from pathlib import Path

from PIL import Image, ImageDraw

CELL = 256


def contact(out: str | Path, images: list[str | Path]) -> None:
    n = len(images)
    cols = max(1, math.ceil(math.sqrt(n)))
    rows = max(1, math.ceil(n / cols))
    sheet = Image.new("RGB", (cols * CELL, rows * CELL), (32, 32, 32))
    d = ImageDraw.Draw(sheet)
    for i, p in enumerate(images):
        im = Image.open(p).convert("RGBA")
        im.thumbnail((CELL - 8, CELL - 8))
        x, y = (i % cols) * CELL, (i // cols) * CELL
        sheet.paste(im, (x + 4, y + 4), im)
        d.rectangle([x, y, x + 34, y + 22], fill=(0, 0, 0))
        d.text((x + 6, y + 5), str(i + 1), fill=(255, 255, 0))
    sheet.save(out)
