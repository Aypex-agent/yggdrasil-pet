"""Assemble a raven's cut parts (full-canvas RGBA PNGs) into reduced sprites
plus the `parts.json` that `pack --huginn/--muninn` takes."""
from __future__ import annotations

import json
import math
from pathlib import Path

import numpy as np
from PIL import Image

from .common import PALETTE, RESERVED_NAMES, load_palette, plumage_by_luminance
from .reduce import ALPHA_CUT, reduce_image

PARTS = ["head", "wing_near", "tail", "legs", "body"]
Z = {"tail": 0, "wing_far": 1, "legs": 2, "body": 3, "head": 4, "wing_near": 5}
# The far wing sits behind and above-left of the near one, and is dimmer.
FAR_OFFSET = (-2, -1)
FAR_DARKEN = 0.6
# Of the overlap with the body, the shoulder is its front-most share.
SHOULDER_FRACTION = 0.3


class AssembleError(Exception):
    pass


def _r(v: float) -> int:
    return math.floor(v + 0.5)


def _opaque(img: Image.Image) -> np.ndarray:
    return np.array(img.convert("RGBA"))[..., 3] >= ALPHA_CUT


def find_feet(legs: Image.Image) -> tuple[float, float]:
    """Mid x of the bottom-most opaque row of the legs, and that row."""
    ys, xs = np.nonzero(_opaque(legs))
    if not len(ys):
        raise AssembleError("legs.png has no opaque pixels")
    y = int(ys.max())
    row = xs[ys == y]
    return (float(row.min() + row.max()) / 2, float(y))


def _centroid(mask: np.ndarray) -> tuple[float, float]:
    ys, xs = np.nonzero(mask)
    return float(xs.mean()) + 0.5, float(ys.mean()) + 0.5


def _joint(part: np.ndarray, body: np.ndarray, front: bool, name: str) -> tuple[float, float]:
    both = part & body
    if not both.any():
        raise AssembleError(f"{name} does not overlap the body")
    if front:
        ys, xs = np.nonzero(both)
        cut = np.quantile(xs, 1 - SHOULDER_FRACTION)
        keep = xs >= cut
        sel = np.zeros_like(both)
        sel[ys[keep], xs[keep]] = True
        both = sel
    return _centroid(both)


def _darken(sprite: Image.Image, pal: list) -> Image.Image:
    # The two darkest non-reserved entries.
    tones = [pal[i][1] for i in plumage_by_luminance(pal)[:2]]
    lum = lambda c: 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]  # noqa: E731
    a = np.array(sprite)
    for y, x in zip(*np.nonzero(a[..., 3])):
        want = lum(a[y, x, :3]) * FAR_DARKEN
        a[y, x, :3] = min(tones, key=lambda t: abs(lum(t) - want))
    return Image.fromarray(a, "RGBA")


def drop_beak_accent(sprite: Image.Image, eye: Image.Image, accent: Image.Image, src: Image.Image,
                     pal: list) -> tuple[Image.Image, Image.Image]:
    """The beak is right of the eye in the side views, and must not glow: drop accent-mask
    pixels beyond the eye's right edge + 1, and give those sprite pixels the nearest
    non-reserved entry to the part's own (box-downscaled) colour there. A head with no eye
    keeps its accents."""
    e = np.array(eye)[..., 3] == 255
    a = np.array(accent)
    if not e.any():
        return sprite, accent
    drop = (a[..., 3] == 255) & (np.arange(a.shape[1])[None, :] > np.nonzero(e)[1].max() + 1)
    if not drop.any():
        return sprite, accent
    a[drop] = 0
    small = np.array(src.convert("RGBA").resize(sprite.size, Image.BOX))[..., :3].astype(np.int32)
    ok = [i for i, (n, _) in enumerate(pal) if n not in RESERVED_NAMES]
    cols = np.array([pal[i][1] for i in ok], dtype=np.int32)
    s = np.array(sprite)
    near = ((small[drop][:, None] - cols[None]) ** 2).sum(2).argmin(1)
    s[drop, :3] = cols[near]
    return Image.fromarray(s, "RGBA"), Image.fromarray(a, "RGBA")


def _crop_box(sprite: Image.Image) -> tuple[int, int, int, int]:
    box = sprite.getchannel("A").point(lambda v: 255 if v >= ALPHA_CUT else 0).getbbox()
    if box is None:
        raise AssembleError("a part reduced to nothing")
    return box


def assemble(parts_dir: str | Path, scale: float, out_dir: str | Path, *,
             feet: tuple[float, float] | None = None, palette: str | Path = PALETTE) -> dict:
    """Reduce the five cut parts at one shared scale, add the far wing, and
    write the PNGs and `parts.json` into OUT_DIR. Returns the document.
    `feet` is in source px; default: found in legs.png (see `find_feet`)."""
    src_dir, out = Path(parts_dir), Path(out_dir)
    pal = load_palette(palette)
    imgs = {}
    for n in PARTS:
        f = src_dir / f"{n}.png"
        if not f.exists():
            raise AssembleError(f"{f} not found")
        imgs[n] = Image.open(f).convert("RGBA")
    if feet is None:
        feet = find_feet(imgs["legs"])
    # Feet on the reduced grid, so origins stay integers.
    fgx, fgy = _r(feet[0] * scale), _r(feet[1] * scale)
    body_mask = _opaque(imgs["body"])
    out.mkdir(parents=True, exist_ok=True)

    def units(p: tuple[float, float]) -> list[float]:
        return [round(p[0] * scale - fgx, 2), round(p[1] * scale - fgy, 2)]

    entries: dict[str, dict] = {}
    sprites: dict[str, Image.Image] = {}
    for n in PARTS:
        sprite, eye, accent = reduce_image(imgs[n], scale, pal)
        if n == "head":
            sprite, accent = drop_beak_accent(sprite, eye, accent, imgs[n], pal)
        l, t, r, b = _crop_box(sprite)
        sprite = sprite.crop((l, t, r, b))
        entry = {"name": n, "file": f"{n}.png", "origin": [l - fgx, t - fgy], "z": Z[n]}
        entry["pivot"] = (units(_centroid(body_mask)) if n == "body"
                          else units(_joint(_opaque(imgs[n]), body_mask, n == "wing_near", n)))
        sprite.save(out / entry["file"])
        sprites[n] = sprite
        for key, m in (("eye_mask", eye), ("accent_mask", accent)):
            m = m.crop((l, t, r, b))
            if m.getchannel("A").getbbox() is None:
                entry[key] = None
                continue
            entry[key] = f"{n}_{key.split('_')[0]}.png"
            m.save(out / entry[key])
        entries[n] = entry

    near = entries["wing_near"]
    far = {"name": "wing_far", "file": "wing_far.png", "z": Z["wing_far"],
           "origin": [near["origin"][0] + FAR_OFFSET[0], near["origin"][1] + FAR_OFFSET[1]],
           "pivot": [round(near["pivot"][0] + FAR_OFFSET[0], 2), round(near["pivot"][1] + FAR_OFFSET[1], 2)],
           "eye_mask": None, "accent_mask": None}
    _darken(sprites["wing_near"], pal).save(out / far["file"])

    head = _opaque(imgs["head"])
    ys, xs = np.nonzero(head)
    tip_x = int(xs.max())
    tip_y = float(np.median(ys[xs == tip_x]))
    beak = units((tip_x + 0.5, tip_y + 0.5))

    doc = {"raven": {"parts": sorted([*entries.values(), far], key=lambda p: p["z"]), "beak_tip": beak,
                     "feet_source": [feet[0], feet[1]], "scale": scale}}
    (out / "parts.json").write_text(json.dumps(doc, indent=2) + "\n")
    return doc
