"""Shrink and quantise sprites to the shared palette, splitting out masks."""
from __future__ import annotations

from pathlib import Path

import numpy as np
from PIL import Image

from .common import load_palette

ALPHA_CUT = 128


def reduce_image(img: Image.Image, scale: float, pal: list) -> tuple[Image.Image, Image.Image, Image.Image]:
    w, h = img.size
    size = (max(1, round(w * scale)), max(1, round(h * scale)))
    small = np.array(img.convert("RGBA").resize(size, Image.BOX))
    opaque = small[..., 3] >= ALPHA_CUT
    colours = np.array([c for _, c in pal], dtype=np.int32)
    d = ((small[..., None, :3].astype(np.int32) - colours[None, None]) ** 2).sum(axis=3)
    idx = d.argmin(axis=2)
    names = [n for n, _ in pal]
    eye = opaque & (idx == names.index("eye"))
    accent = opaque & (idx == names.index("accent"))
    idx = np.where(eye | accent, names.index("dark"), idx)
    out = np.zeros(small.shape, dtype=np.uint8)
    out[..., :3] = colours[idx]
    out[..., 3] = np.where(opaque, 255, 0)
    out[~opaque] = 0

    def mask(m: np.ndarray) -> Image.Image:
        a = np.zeros(m.shape + (4,), dtype=np.uint8)
        a[m] = 255
        return Image.fromarray(a, "RGBA")

    return Image.fromarray(out, "RGBA"), mask(eye), mask(accent)


def reduce_dir(in_dir: str | Path, out_dir: str | Path, scale: float, palette: str | Path) -> list[str]:
    pal = load_palette(palette)
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    done = []
    for f in sorted(Path(in_dir).glob("*.png")):
        sprite, eye, accent = reduce_image(Image.open(f), scale, pal)
        sprite.save(out / f.name)
        eye.save(out / f"{f.stem}_eye.png")
        accent.save(out / f"{f.stem}_accent.png")
        done.append(f.name)
    return done
