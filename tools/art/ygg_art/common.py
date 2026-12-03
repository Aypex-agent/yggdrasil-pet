"""Shared helpers: palette loading, connected-component labelling."""
from __future__ import annotations

import json
from collections import deque
from pathlib import Path

import numpy as np


def hex_rgb(h: str) -> tuple[int, int, int]:
    h = h.lstrip("#")
    return int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16)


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
