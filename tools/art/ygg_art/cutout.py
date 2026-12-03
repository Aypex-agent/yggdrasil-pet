"""Key a flat background out of a sheet and split it into parts."""
from __future__ import annotations

import json
from pathlib import Path

import numpy as np
from PIL import Image

from .common import hex_rgb, label

MIN_PART_PX = 400


def cutout(sheet: str | Path, key: str, tol: float, out_dir: str | Path) -> list[dict]:
    img = np.array(Image.open(sheet).convert("RGB")).astype(np.float64)
    h, w, _ = img.shape
    dist = np.sqrt(((img - np.array(hex_rgb(key), dtype=np.float64)) ** 2).sum(axis=2))
    near = dist <= tol
    # Background = key-coloured regions connected to the border.
    lab, n = label(near, eight=False)
    border = set(np.unique(np.concatenate([lab[0], lab[-1], lab[:, 0], lab[:, -1]])).tolist())
    border.discard(0)
    bg = np.isin(lab, list(border)) if border else np.zeros_like(near)
    alpha = ~bg
    # Erode 1 px (4-neighbourhood); the image edge counts as empty.
    p = np.pad(alpha, 1, constant_values=False)
    alpha = alpha & p[:-2, 1:-1] & p[2:, 1:-1] & p[1:-1, :-2] & p[1:-1, 2:]
    comp, count = label(alpha, eight=True)
    rgba = np.dstack([img.astype(np.uint8), np.where(alpha, 255, 0).astype(np.uint8)])
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    parts = []
    for c in range(1, count + 1):
        m = comp == c
        if int(m.sum()) < MIN_PART_PX:
            continue
        ys, xs = np.nonzero(m)
        x0, x1, y0, y1 = int(xs.min()), int(xs.max()) + 1, int(ys.min()), int(ys.max()) + 1
        crop = rgba[y0:y1, x0:x1].copy()
        crop[~m[y0:y1, x0:x1]] = 0
        name = f"part_{len(parts) + 1}.png"
        Image.fromarray(crop, "RGBA").save(out / name)
        parts.append({"file": name, "bbox": [x0, y0, x1 - x0, y1 - y0]})
    (out / "parts.draft.json").write_text(json.dumps(parts, indent=2) + "\n")
    return parts
