"""Shrink and quantise sprites to the shared palette, splitting out masks."""
from __future__ import annotations

from pathlib import Path

import numpy as np
from PIL import Image

from .common import dark_index, label, load_palette, near_key

ALPHA_CUT = 128
# Fraction of a downscaled pixel the reserved colour must cover to become a mask pixel.
MASK_COVERAGE = 0.25
# A reserved-colour blob smaller than this (source px) is noise; a bigger one
# that no downscaled pixel covers enough (an eye split over a cell corner)
# still keeps one mask pixel.
MIN_MASK_COMPONENT_PX = 4


def reduce_image(img: Image.Image, scale: float, pal: list) -> tuple[Image.Image, Image.Image, Image.Image]:
    rgba = img.convert("RGBA")
    w, h = rgba.size
    size = (max(1, round(w * scale)), max(1, round(h * scale)))
    small = np.array(rgba.resize(size, Image.BOX))
    opaque = small[..., 3] >= ALPHA_CUT
    colours = np.array([c for _, c in pal], dtype=np.int32)
    names = [n for n, _ in pal]

    def nearest(px: np.ndarray) -> np.ndarray:
        d = ((px[..., None, :3].astype(np.int32) - colours[None, None]) ** 2).sum(axis=3)
        return d.argmin(axis=2)

    # Reserved colours are found at source resolution, where a small dot is
    # still pure; box-blending first would mix it into its surroundings.
    src = np.array(rgba)
    src_idx = nearest(src)
    # Key-coloured strays are background the cutout missed, not eyes, even
    # though the key's nearest palette entry is `eye`.
    src_opaque = (src[..., 3] >= ALPHA_CUT) & ~near_key(src)

    def shrink(m: np.ndarray) -> np.ndarray:
        return np.array(Image.fromarray(m.astype(np.float32), "F").resize(size, Image.BOX))

    src_eye = src_opaque & (src_idx == names.index("eye"))
    src_accent = src_opaque & (src_idx == names.index("accent"))
    cov_eye, cov_accent = shrink(src_eye), shrink(src_accent)
    eye = opaque & (cov_eye >= MASK_COVERAGE) & (cov_eye >= cov_accent)
    accent = opaque & (cov_accent >= MASK_COVERAGE) & (cov_accent > cov_eye)

    def rescue(src_mask: np.ndarray, mine: np.ndarray, other: np.ndarray) -> None:
        """One mask pixel for each blob no downscaled pixel covers enough."""
        lab, n = label(src_mask, eight=True)
        for c in range(1, n + 1):
            blob = lab == c
            if int(blob.sum()) < MIN_MASK_COMPONENT_PX:
                continue
            cov = shrink(blob)
            if (cov >= MASK_COVERAGE).any():
                continue
            y, x = np.unravel_index(int(cov.argmax()), cov.shape)
            if opaque[y, x] and not other[y, x]:
                mine[y, x] = True

    rescue(src_eye, eye, accent)
    rescue(src_accent, accent, eye)

    idx = nearest(small)
    # Mask pixels keep their own reserved colour in the sprite (the art's red
    # eye and cyan accent, shown at rest). Elsewhere a blended pixel must not
    # fall back to a reserved colour: it goes dark.
    reserved = np.isin(idx, [names.index("eye"), names.index("accent")])
    idx = np.where(reserved, dark_index(pal), idx)
    idx = np.where(eye, names.index("eye"), idx)
    idx = np.where(accent, names.index("accent"), idx)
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
