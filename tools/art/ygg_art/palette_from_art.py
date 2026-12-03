"""Derive the shared palette from the art itself: deterministic k-means in Lab."""
from __future__ import annotations

import json
from pathlib import Path

import numpy as np
from PIL import Image

from .common import hex_rgb
from .keying import key

EYE_HEX, ACCENT_HEX = "#ff0040", "#00b8cc"
RESERVED = {"eye": hex_rgb(EYE_HEX), "accent": hex_rgb(ACCENT_HEX)}
MIN_RESERVED_DIST = 120.0
# Pixels this close (RGB) to a reserved colour are the eye or an accent, not plumage.
EXCLUDE_DIST = 50.0
ALPHA_CUT = 128
SEED = 0
MAX_SAMPLES = 150_000
ITERATIONS = 40


def bird_pixels(path: str | Path) -> np.ndarray:
    """(N, 3) uint8 of the bird's pixels: alpha for RGBA, corner keying for RGB."""
    im = Image.open(path)
    if im.mode == "RGBA":
        a = np.array(im)
        return a[a[..., 3] >= ALPHA_CUT][:, :3]
    a = np.array(im.convert("RGB"))
    return a[key(a)]


def _lin(c: np.ndarray) -> np.ndarray:
    c = c / 255.0
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)


def rgb_to_lab(rgb: np.ndarray) -> np.ndarray:
    m = np.array([[0.4124564, 0.3575761, 0.1804375],
                  [0.2126729, 0.7151522, 0.0721750],
                  [0.0193339, 0.1191920, 0.9503041]])
    xyz = _lin(np.asarray(rgb, dtype=np.float64)) @ m.T / np.array([0.95047, 1.0, 1.08883])
    f = np.where(xyz > 216 / 24389, np.cbrt(xyz), (24389 / 27 * xyz + 16) / 116)
    return np.stack([116 * f[..., 1] - 16, 500 * (f[..., 0] - f[..., 1]), 200 * (f[..., 1] - f[..., 2])], axis=-1)


def _lum(c) -> float:
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]


def _kmeans(x: np.ndarray, k: int, rng: np.random.Generator) -> np.ndarray:
    """k-means++ seeding then Lloyd's; returns (k, 3) centres in the space of x."""
    centres = [x[rng.integers(len(x))]]
    d2 = ((x - centres[0]) ** 2).sum(1)
    for _ in range(k - 1):
        total = d2.sum()
        if total <= 0:
            break
        centres.append(x[rng.choice(len(x), p=d2 / total)])
        d2 = np.minimum(d2, ((x - centres[-1]) ** 2).sum(1))
    c = np.array(centres)
    for _ in range(ITERATIONS):
        lab = ((x[:, None] - c[None]) ** 2).sum(2).argmin(1)
        new = c.copy()
        for i in range(len(c)):
            sel = x[lab == i]
            if len(sel):
                new[i] = sel.mean(0)
        if np.allclose(new, c):
            break
        c = new
    return c


def _push_away(c: np.ndarray, r: tuple[int, int, int]) -> np.ndarray:
    """Move c away from r until 120 apart, checked on the rounded colour (what the palette stores).

    Straight away from r is the nearest such colour. Where the RGB cube blocks
    that (a centre beyond r toward a corner), the nearest result over a spread
    of other directions is taken instead. Each channel moves monotonically, so
    a 1-unit walk clipped at every step is the clipped straight line.
    """
    r = np.array(r, dtype=np.float64)
    v = c - r
    if not v.any():
        v = np.array([1.0, 1.0, 1.0])
    n = 256
    k = np.arange(n) + 0.5
    phi = np.arccos(1 - 2 * k / n)
    theta = np.pi * (1 + 5 ** 0.5) * k
    dirs = np.stack([np.cos(theta) * np.sin(phi), np.sin(theta) * np.sin(phi), np.cos(phi)], axis=1)
    dirs = np.vstack([v / np.linalg.norm(v), dirs])
    t = np.arange(600, dtype=np.float64)
    pts = np.clip(c[None, None] + t[:, None, None] * dirs[None], 0, 255)   # (steps, dirs, 3)
    ok = np.linalg.norm(np.round(pts) - r, axis=2) >= MIN_RESERVED_DIST
    if ok[:, 0].any():
        return pts[ok[:, 0].argmax(), 0]
    first = np.where(ok.any(0), ok.argmax(0), -1)
    cands = [pts[first[j], j] for j in range(len(dirs)) if first[j] >= 0]
    return min(cands, key=lambda o: np.linalg.norm(o - c))


def derive_palette(paths: list, n: int = 14, *, seed: int = SEED, notes: list | None = None) -> list[tuple[str, tuple[int, int, int]]]:
    """n plumage colours (named c00.. by luminance) plus the reserved eye and accent."""
    px = np.concatenate([bird_pixels(p) for p in paths]).astype(np.float64)
    for r in RESERVED.values():
        px = px[np.linalg.norm(px - np.array(r), axis=1) > EXCLUDE_DIST]
    if len(px) == 0:
        raise ValueError("no bird pixels to build a palette from")
    rng = np.random.default_rng(seed)
    if len(px) > MAX_SAMPLES:
        px = px[rng.choice(len(px), MAX_SAMPLES, replace=False)]
    lab = rgb_to_lab(px)
    c = _kmeans(lab, n, rng)
    # Back to RGB as the mean of each cluster's pixels (Lab is only the metric).
    idx = ((lab[:, None] - c[None]) ** 2).sum(2).argmin(1)
    cols = []
    for i in range(len(c)):
        sel = px[idx == i]
        cols.append(sel.mean(0) if len(sel) else px[rng.integers(len(px))])
    out = []
    for col in cols:
        for rname, r in RESERVED.items():
            before = col
            col = _push_away(col, r)
            if not np.array_equal(before, col):
                if notes is not None:
                    notes.append(f"centre {tuple(int(round(v)) for v in before)} pushed from {rname} to {tuple(int(round(v)) for v in col)}")
        out.append(tuple(int(round(v)) for v in col))
    out = sorted(set(out), key=_lum)
    pal = [(f"c{i:02d}", c3) for i, c3 in enumerate(out)]
    return pal + list(RESERVED.items())


def write_palette(pal: list, path: str | Path) -> None:
    lines = []
    for i, (name, c) in enumerate(pal):
        alias = ', "alias": "dark"' if i == 0 else ""
        lines.append(f'  {{"name": "{name}", "hex": "#{c[0]:02x}{c[1]:02x}{c[2]:02x}"{alias}}}')
    Path(path).write_text("[\n" + ",\n".join(lines) + "\n]\n")
