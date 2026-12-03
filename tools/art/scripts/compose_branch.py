"""Compose the branch strip: the picked render's tip and base around a seamless
middle tile taken from a generated straight-limb section.

The picked branch (seed 5203) has only ~50 px of steady limb at 1/5 scale, and
a tile that short reads as a repeating rope across a 1900 px band. So the
middle comes from a separate img2img render of a long straight limb section
(workflow `branch_mid.json`), keyed with `cut_branch.py`.

Layout of the output strip, at source resolution (every width a multiple of
the 1/SCALE box, so slice edges land on reduced pixels):

    [ pick tip | T | T | pick base ]

T is L px of the generated section made periodic: its last O columns fade into
the O columns before its start, so T's last column continues into its first.
The pick's tip fades over its last O columns into T's tail, and the base's
first O columns fade from T's head, so tip -> T and T -> base are native too.
Blends are premultiplied (keyed pixels keep the backdrop colour under alpha 0).

Before that, the middle's bark is optionally median-filtered (--median) and
then matched to the pick's (per-channel mean and spread over opaque pixels in
--ref): the render comes out bluer and more speckled, which would quantise to
the birds' cyan entries and to dark holes.

The tip slice is [pick tip | T] (at least one middle tile wide, as the art
format requires); the middle slice is the second T; the base is the rest.

    uv run --project tools/art python tools/art/scripts/compose_branch.py \
        PICK_CUT.png MID_CUT.png --g0 X --len L OUT.png

PICK_CUT is the keyed pick in its original 1536x640 frame (cut_branch.py
output, not cropped). MID_CUT is the keyed middle render (1536x384), whose row
0 sits at pick row MID_ROW. Prints the reduced cut positions for `ygg-art
branch --cuts`.
"""
from __future__ import annotations

import argparse

import numpy as np
from PIL import Image, ImageFilter

SCALE_DIV = 5          # reduce --scale 0.2
TIP_X0 = 48            # pick's left-most opaque column, rounded to the box grid start
TIP_END = 403          # pick column where the steady section starts (the tip ends)
BASE_START = 648       # pick column where the twigs begin (the base starts)
ROW0, ROW1 = 41, 521   # rows kept: 480 = 96 reduced px (clips 2 rows of a twig tip)
MID_ROW = 240          # pick row of the middle render's row 0
O = 100                # blend length, source px (20 reduced px)


def premul(a: np.ndarray) -> np.ndarray:
    a = a.astype(np.float64)
    out = a.copy()
    out[..., :3] *= a[..., 3:4] / 255.0
    return out


def unpremul(p: np.ndarray) -> np.ndarray:
    out = p.copy()
    al = np.maximum(p[..., 3:4], 1e-6)
    out[..., :3] = np.where(p[..., 3:4] > 0, p[..., :3] * 255.0 / al, 0)
    return np.clip(np.round(out), 0, 255).astype(np.uint8)


def ramp(n: int) -> np.ndarray:
    """Weights 0 -> 1 over n columns (exclusive of 1), shaped for broadcasting."""
    return (np.arange(n) / n)[None, :, None]


def smooth(mid: np.ndarray, size: int) -> np.ndarray:
    """Median-filter the colour (not the alpha) to calm speckle that quantises to holes."""
    if size <= 1:
        return mid
    rgb = Image.fromarray(np.ascontiguousarray(mid[..., :3])).filter(ImageFilter.MedianFilter(size))
    out = mid.copy()
    out[..., :3] = np.array(rgb)
    return out


def match_colours(mid: np.ndarray, pick: np.ndarray, ref_box: tuple[int, int, int, int]) -> np.ndarray:
    """Per-channel mean/std transfer of the middle's opaque pixels onto the pick's opaque pixels in ref_box (x0, y0, x1, y1)."""
    x0, y0, x1, y1 = ref_box
    ref = pick[y0:y1, x0:x1]
    ref = ref[ref[..., 3] >= 128][:, :3].astype(np.float64)
    op = mid[..., 3] >= 128
    src = mid[op][:, :3].astype(np.float64)
    out = mid.copy()
    m = (src - src.mean(0)) / np.maximum(src.std(0), 1e-6) * ref.std(0) + ref.mean(0)
    out[op, :3] = np.clip(np.round(m), 0, 255).astype(np.uint8)
    return out


def compose(pick: np.ndarray, mid: np.ndarray, g0: int, length: int,
            ref_box: tuple[int, int, int, int] = (TIP_X0, 0, BASE_START, 640), median: int = 0) -> tuple[np.ndarray, int, int]:
    mid = match_colours(smooth(mid, median), pick, ref_box)
    assert length % SCALE_DIV == 0 and g0 >= O and g0 + length <= mid.shape[1]
    h = pick.shape[0]
    g = np.zeros((h, mid.shape[1], 4))
    g[MID_ROW:MID_ROW + mid.shape[0]] = premul(mid)[: h - MID_ROW]
    p = premul(pick)

    t = g[:, g0:g0 + length].copy()
    w = ramp(O)
    t[:, length - O:] = (1 - w) * g[:, g0 + length - O:g0 + length] + w * g[:, g0 - O:g0]

    tip = p[:, TIP_X0:TIP_END].copy()
    tip[:, -O:] = (1 - w) * tip[:, -O:] + w * t[:, length - O:]

    base = p[:, BASE_START:].copy()
    base[:, :O] = (1 - w) * t[:, :O] + w * base[:, :O]

    strip = np.concatenate([tip, t, t, base], axis=1)[ROW0:ROW1]
    tip_w = TIP_END - TIP_X0 + length
    return unpremul(strip), tip_w // SCALE_DIV, (tip_w + length) // SCALE_DIV


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("pick")
    ap.add_argument("mid")
    ap.add_argument("--g0", type=int, required=True)
    ap.add_argument("--len", dest="length", type=int, required=True)
    ap.add_argument("--ref", default=f"{TIP_X0},0,{BASE_START},640",
                    help="x0,y0,x1,y1: the pick's box whose bark the middle is matched to")
    ap.add_argument("--median", type=int, default=0, help="median filter size for the middle's colour (0 = off)")
    ap.add_argument("out")
    a = ap.parse_args()
    pick = np.array(Image.open(a.pick).convert("RGBA"))
    mid = np.array(Image.open(a.mid).convert("RGBA"))
    strip, tip_end, base_start = compose(pick, mid, a.g0, a.length,
                                         tuple(int(v) for v in a.ref.split(",")), a.median)
    Image.fromarray(strip, "RGBA").save(a.out)
    print(f"strip {strip.shape[1]}x{strip.shape[0]}; reduced cuts --cuts {tip_end},{base_start}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
