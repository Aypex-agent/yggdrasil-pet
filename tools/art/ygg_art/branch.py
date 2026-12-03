"""Slice a reduced branch into tip / middle / base and derive its lines."""
from __future__ import annotations

import json
from pathlib import Path

import numpy as np
from PIL import Image

SEAM_MAX = 24.0
LINE_END_MAX = 2.0
SAMPLE = 4


class SeamError(Exception):
    pass


def seam_error(img: Image.Image) -> float:
    """Mean RGB difference between the first and last columns.

    Transparent pixels count as black; an opaque/transparent mismatch counts 255.
    """
    a = np.array(img.convert("RGBA")).astype(np.float64)
    first, last = a[:, 0], a[:, -1]
    op_f, op_l = first[:, 3] >= 128, last[:, 3] >= 128
    diff = np.abs(first[:, :3] - last[:, :3]).mean(axis=1)
    diff = np.where(op_f & op_l, diff, np.where(op_f | op_l, 255.0, 0.0))
    return float(diff.mean())


def column_rows(img: Image.Image) -> tuple[np.ndarray, np.ndarray]:
    """Per column: first opaque row and opaque mid-row (top-down). Gaps are interpolated."""
    op = np.array(img.convert("RGBA"))[..., 3] >= 128
    h, w = op.shape
    top = np.full(w, np.nan)
    mid = np.full(w, np.nan)
    for x in range(w):
        ys = np.nonzero(op[:, x])[0]
        if len(ys):
            top[x] = ys[0]
            mid[x] = (ys[0] + ys[-1]) / 2.0
    ok = ~np.isnan(top)
    if not ok.any():
        raise SeamError("slice has no opaque pixels")
    xs = np.arange(w)
    return np.interp(xs, xs[ok], top[ok]), np.interp(xs, xs[ok], mid[ok])


def polyline(rows: np.ndarray, height: int) -> list[list[float]]:
    """Sample every SAMPLE px, ending exactly at x = width. y is from the bottom edge, up negative."""
    w = len(rows)
    xs = list(range(0, w, SAMPLE))
    pts = [[float(x), float(rows[x]) - height] for x in xs]
    if pts[-1][0] < w:
        pts.append([float(w), float(rows[w - 1]) - height])
    return pts


def line_end_error(img: Image.Image) -> float:
    top, mid = column_rows(img)
    return float(max(abs(top[0] - top[-1]), abs(mid[0] - mid[-1])))


def tile3(img: Image.Image) -> Image.Image:
    w, h = img.size
    sheet = Image.new("RGBA", (w * 3, h), (255, 0, 255, 255))
    for i in range(3):
        sheet.alpha_composite(img.convert("RGBA"), (i * w, 0))
    return sheet


def branch(src: str | Path, out_dir: str | Path, cuts: tuple[int, int], height: int, force: bool = False) -> dict:
    img = Image.open(src).convert("RGBA")
    w, h = img.size
    tip_end, base_start = cuts
    if not (0 < tip_end < base_start < w):
        raise SeamError(f"cuts {cuts} must satisfy 0 < tip_end < base_start < {w}")
    if tip_end < base_start - tip_end:
        raise SeamError(f"tip ({tip_end} px) is narrower than the middle ({base_start - tip_end} px); "
                        "the tip must be at least one middle tile wide: move the tip cut right or the base cut left (--force does not override this)")
    slices = {
        "tip": img.crop((0, 0, tip_end, h)),
        "middle": img.crop((tip_end, 0, base_start, h)),
        "base": img.crop((base_start, 0, w, h)),
    }
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    mid = slices["middle"]
    seam, ends = seam_error(mid), line_end_error(mid)
    tile3(mid).save(out / "seam_check.png")
    report = {"seam_error": seam, "line_end_error": ends}
    print(f"seam: mean RGB column difference {seam:.2f} (max {SEAM_MAX}); "
          f"middle line ends differ by {ends:.2f} px (max {LINE_END_MAX})")
    failures = []
    if seam > SEAM_MAX:
        failures.append(f"seam error {seam:.2f} > {SEAM_MAX}")
    if ends > LINE_END_MAX:
        failures.append(f"middle line ends differ by {ends:.2f} px > {LINE_END_MAX}")
    if failures and not force:
        raise SeamError("; ".join(failures) + " (use --force to write anyway)")
    doc: dict = {"height": height}
    for name, im in slices.items():
        im.save(out / f"{name}.png")
        top, centre = column_rows(im)
        doc[name] = {
            "file": f"{name}.png",
            "centreline": polyline(centre, im.height),
            "perch": polyline(top, im.height),
        }
    (out / "branch.json").write_text(json.dumps(doc, indent=2) + "\n")
    return report
