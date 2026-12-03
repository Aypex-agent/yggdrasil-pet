"""Shared helpers: palette loading, connected-component labelling."""
from __future__ import annotations

import json
from collections import deque
from pathlib import Path

import numpy as np

# The flat background colour sheets are generated on, and how far (RGB
# distance) a pixel may stray from it and still be background. Nothing in the
# palette is near it.
KEY = "#ff00ff"
KEY_TOL = 60.0
# The shared palette: tools/art/palette.json, found from this package, not the cwd.
PALETTE = Path(__file__).resolve().parents[1] / "palette.json"


def hex_rgb(h: str) -> tuple[int, int, int]:
    h = h.lstrip("#")
    return int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16)


def near_key(rgb: np.ndarray, key: str = KEY, tol: float = KEY_TOL) -> np.ndarray:
    """True where an (..., 3) RGB array is within `tol` of the key colour."""
    d = rgb[..., :3].astype(np.float64) - np.array(hex_rgb(key), dtype=np.float64)
    return np.sqrt((d**2).sum(axis=-1)) <= tol


def load_palette(path: str | Path) -> list[tuple[str, tuple[int, int, int]]]:
    entries = json.loads(Path(path).read_text())
    return [(e["name"], hex_rgb(e["hex"])) for e in entries]


def label(mask: np.ndarray, eight: bool = True) -> tuple[np.ndarray, int]:
    """BFS component labelling of a boolean mask. Labels start at 1."""
    h, w = mask.shape
    out = np.zeros((h, w), dtype=np.int32)
    flat = mask.ravel().tolist()
    lab = [0] * (h * w)
    steps = [(-1, 0), (1, 0), (0, -1), (0, 1)]
    if eight:
        steps += [(-1, -1), (-1, 1), (1, -1), (1, 1)]
    n = 0
    for start in range(h * w):
        if not flat[start] or lab[start]:
            continue
        n += 1
        lab[start] = n
        q = deque([start])
        while q:
            i = q.popleft()
            y, x = divmod(i, w)
            for dy, dx in steps:
                yy, xx = y + dy, x + dx
                if 0 <= yy < h and 0 <= xx < w:
                    j = yy * w + xx
                    if flat[j] and not lab[j]:
                        lab[j] = n
                        q.append(j)
    out[:] = np.array(lab, dtype=np.int32).reshape(h, w)
    return out, n


RESERVED_NAMES = ("eye", "accent")


def _lum(c) -> float:
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]


def plumage_by_luminance(pal: list) -> list[int]:
    """Indices of the non-reserved entries, darkest first."""
    return sorted((i for i, (n, _) in enumerate(pal) if n not in RESERVED_NAMES), key=lambda i: _lum(pal[i][1]))


def dark_index(pal: list) -> int:
    """The entry stray reserved-colour pixels fall back to: one named `dark`, else the darkest plumage."""
    for i, (n, _) in enumerate(pal):
        if n == "dark":
            return i
    return plumage_by_luminance(pal)[0]
