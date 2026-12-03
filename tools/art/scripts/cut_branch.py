"""Key a branch render out of its backdrop.

Default (the picked branch, seed 5203): flat purple backdrop plus a darker
purple drop shadow. The shadow colour also appears inside the bark as texture,
so a pixel is dropped only when it is backdrop- or shadow-coloured AND connected
to the backdrop through such pixels (flood fill from the backdrop). Purple bark
streaks enclosed by the branch stay.

--span (the straight middle-section renders, `branch_mid.json`): the backdrop
is a soft grey-purple gradient close to the bark's own tones, so colour keying
punches holes in the limb. These renders are one horizontal limb with a dark
outline, so per column the limb is the span between the first pixel, from the
top and from the bottom, that differs strongly from that end's corner colour.

    uv run --project tools/art python tools/art/scripts/cut_branch.py [--span] IN OUT.png
"""
from __future__ import annotations

import sys

import numpy as np
from PIL import Image

BG_TOL = 60      # RGB L1 from the corner backdrop
SHADOW_TOL = 40  # RGB L1 from the sampled shadow colour
SPAN_TOL = 90    # RGB L1 from the end's corner colour that marks the limb's outline


def _dilate(m: np.ndarray) -> np.ndarray:
    d = m.copy()
    d[1:] |= m[:-1]
    d[:-1] |= m[1:]
    d[:, 1:] |= m[:, :-1]
    d[:, :-1] |= m[:, 1:]
    return d


def _erode(m: np.ndarray) -> np.ndarray:
    return ~_dilate(~m)


def _clean(keep: np.ndarray) -> np.ndarray:
    """Open (drop 1-px specks and fringe), then close (fill 1-px nicks)."""
    keep = _dilate(_erode(keep))
    return _erode(_dilate(keep))


def cut(img: np.ndarray, shadow: tuple[int, int, int]) -> np.ndarray:
    a = img.astype(int)
    corners = np.array([a[4, 4], a[4, -5], a[-5, 4], a[-5, -5]]).mean(0)
    bg = np.abs(a - corners).sum(-1) < BG_TOL
    sh = np.abs(a - np.array(shadow)).sum(-1) < SHADOW_TOL
    passable = bg | sh
    outside = bg.copy()
    while True:
        grown = _dilate(outside) & passable
        if (grown == outside).all():
            break
        outside = grown
    keep = _clean(~outside)
    return np.dstack([img[..., :3], np.where(keep, 255, 0)]).astype(np.uint8)


def cut_span(img: np.ndarray) -> np.ndarray:
    a = img.astype(int)
    top_bg = (a[4, 4] + a[4, -5]) / 2.0
    bot_bg = (a[-5, 4] + a[-5, -5]) / 2.0
    far_top = np.abs(a - top_bg).sum(-1) > SPAN_TOL
    far_bot = np.abs(a - bot_bg).sum(-1) > SPAN_TOL
    h, w = far_top.shape
    keep = np.zeros((h, w), bool)
    for x in range(w):
        t = np.nonzero(far_top[:, x])[0]
        b = np.nonzero(far_bot[:, x])[0]
        if len(t) and len(b) and t[0] <= b[-1]:
            keep[t[0]:b[-1] + 1, x] = True
    keep = _clean(keep)
    return np.dstack([img[..., :3], np.where(keep, 255, 0)]).astype(np.uint8)


def main(argv: list[str]) -> int:
    span = "--span" in argv
    src, out = [a for a in argv[1:] if a != "--span"]
    img = np.array(Image.open(src).convert("RGB"))
    rgba = cut_span(img) if span else cut(img, (64, 31, 73))
    Image.fromarray(rgba, "RGBA").save(out)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
