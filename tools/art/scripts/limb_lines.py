"""Re-derive the base slice's perch and centreline from the main limb only.

`ygg-art branch` takes each column's first opaque row as the perch, which in
the base is the top of the upward twigs: a raven pacing there would stand at
the band's top edge. This follows the limb instead: per column it takes the
opaque run that overlaps the previous column's limb run most (starting from
the longest run in column 0). Where the run's top jumps by more than JUMP px
in one column (a twig fusing in, a pit splitting the run), the perch only
creeps RISE px per column toward it, so it keeps to the limb's line rather
than climbing the twig; the bottom edge is treated the same way for a prong
joining from below. Gaps of
a few px (dark pits the keying took out) do not split a run.

    uv run --project tools/art python tools/art/scripts/limb_lines.py BRANCH_DIR
"""
from __future__ import annotations

import json
import sys
from pathlib import Path

import numpy as np
from PIL import Image

RISE = 0.25  # px per column an edge creeps after a sudden jump
GAP = 10     # vertical gaps up to this many px (dark pits keyed out) join runs
JUMP = 3     # an edge moving more than this in one column is a fused twig, prong or pit
SAMPLE = 4


def runs(col: np.ndarray) -> list[tuple[int, int]]:
    ys = np.nonzero(col)[0]
    out: list[tuple[int, int]] = []
    for y in ys:
        if out and y <= out[-1][1] + 1 + GAP:
            out[-1] = (out[-1][0], int(y))
        else:
            out.append((int(y), int(y)))
    return out


def limb_rows(op: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    h, w = op.shape
    top = np.zeros(w)
    mid = np.zeros(w)
    prev: tuple[float, float] | None = None
    for x in range(w):
        rs = runs(op[:, x])
        if not rs:
            if prev is None:
                raise ValueError("column 0 of the base is empty")
            top[x], mid[x] = top[x - 1], mid[x - 1]
            continue
        if prev is None:
            run = max(rs, key=lambda r: r[1] - r[0])
            t = float(run[0])
        else:
            def overlap(r: tuple[int, int]) -> float:
                return min(r[1], prev[1]) - max(r[0], prev[0])
            run = max(rs, key=overlap)
            t = float(run[0])
            if abs(t - prev[0]) > JUMP:
                t = prev[0] + RISE * np.sign(t - prev[0])
        b = float(run[1])
        if prev is not None and abs(b - prev[1]) > JUMP:
            b = prev[1] + RISE * np.sign(b - prev[1])
        top[x], mid[x] = t, (t + b) / 2.0
        prev = (t, b)
    return top, mid


def polyline(rows: np.ndarray, height: int) -> list[list[float]]:
    w = len(rows)
    pts = [[float(x), float(rows[x]) - height] for x in range(0, w, SAMPLE)]
    if pts[-1][0] < w:
        pts.append([float(w), float(rows[w - 1]) - height])
    return pts


def main(argv: list[str]) -> int:
    d = Path(argv[1])
    doc = json.loads((d / "branch.json").read_text())
    img = Image.open(d / doc["base"]["file"]).convert("RGBA")
    op = np.array(img)[..., 3] >= 128
    top, mid = limb_rows(op)
    doc["base"]["perch"] = polyline(top, img.height)
    doc["base"]["centreline"] = polyline(mid, img.height)
    (d / "branch.json").write_text(json.dumps(doc, indent=2) + "\n")
    print("base perch rows:", " ".join(f"{t:.0f}" for t in top[::12]))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
