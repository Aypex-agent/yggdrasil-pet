"""Cut a hero raven into paper-doll parts using a colour-coded segmentation map.

Inputs (all 1024x1024, same pose and position, from the hero/no-wing/segmentation
edits in tools/art/workflows/):
  hero    the chosen raven (head, wing, tail come from here)
  nowing  the same raven with the near wing removed (body and legs come from here,
          so the body is complete under the wing)
  seg     flat colour map: head red, wing green, tail blue, legs (and beak) yellow,
          body white, background black

Writes <out>/{head,wing_near,tail,legs,body}.png as RGBA at source resolution, plus
<out>/preview.png (reassembled and exploded). Run:
  uv run --project tools/art python -I tools/art/scripts/cut_by_seg.py HERO NOWING SEG OUT
"""

import sys
from collections import deque
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

SEG = {"head": (220, 20, 30), "wing": (10, 160, 60), "tail": (10, 110, 210),
       "yellow": (250, 220, 30), "body": (250, 250, 250), "bg": (0, 0, 0)}
KEY_DIST = 55          # RGB L1 distance from the backdrop that counts as bird
BEAK_SPLIT_Y = 600     # yellow above this is beak (head), below is legs
OVERLAP = {"head": 6, "tail": 6, "legs": 4, "body": 4}   # joint overlap, source px


def load(path, nearest=False):
    im = Image.open(path).convert("RGB")
    if im.size != (1024, 1024):
        im = im.resize((1024, 1024), Image.NEAREST if nearest else Image.LANCZOS)
    return np.asarray(im).astype(int)


def key(img):
    corners = np.array([img[4, 4], img[4, -5], img[-5, 4], img[-5, -5]]).mean(0)
    return np.abs(img - corners).sum(-1) > KEY_DIST


def fill_holes(mask):
    im = Image.fromarray(((~mask) * 255).astype(np.uint8)).copy()
    ImageDraw.floodfill(im, (0, 0), 128)
    return mask | (np.asarray(im) == 255)


def largest(mask):
    h, w = mask.shape
    seen = np.zeros_like(mask)
    best = []
    for y0, x0 in zip(*np.where(mask)):
        if seen[y0, x0]:
            continue
        q = deque([(y0, x0)])
        seen[y0, x0] = True
        comp = []
        while q:
            y, x = q.popleft()
            comp.append((y, x))
            for dy in (-1, 0, 1):
                for dx in (-1, 0, 1):
                    ny, nx = y + dy, x + dx
                    if 0 <= ny < h and 0 <= nx < w and mask[ny, nx] and not seen[ny, nx]:
                        seen[ny, nx] = True
                        q.append((ny, nx))
        if len(comp) > len(best):
            best = comp
    out = np.zeros_like(mask)
    if best:
        ys, xs = zip(*best)
        out[list(ys), list(xs)] = True
    return out


def grow(mask, px):
    if px <= 0:
        return mask
    im = Image.fromarray((mask * 255).astype(np.uint8)).filter(ImageFilter.MaxFilter(2 * px + 1))
    return np.asarray(im) > 0


def main(hero_p, nowing_p, seg_p, out_p):
    hero, now, seg = load(hero_p), load(nowing_p), load(seg_p, nearest=True)
    h, w = seg.shape[:2]
    yy = np.mgrid[0:h, 0:w][0]
    names = list(SEG)
    lab = np.argmin(((seg[..., None, :] - np.array([SEG[n] for n in names])) ** 2).sum(-1), -1)
    m = lambda n: lab == names.index(n)
    hero_bird = fill_holes(largest(key(hero)))
    now_bird = fill_holes(largest(key(now)))
    head = fill_holes(largest(m("head") | (m("yellow") & (yy < BEAK_SPLIT_Y))))
    legs = largest(m("yellow") & (yy >= BEAK_SPLIT_Y))
    wing = largest(m("wing"))
    tail = largest(m("tail"))
    body = fill_holes(largest(m("body") | m("wing")))
    parts = {
        "head": (grow(head, OVERLAP["head"]) & hero_bird, hero),
        "wing_near": (wing & hero_bird, hero),
        "tail": (grow(tail, OVERLAP["tail"]) & hero_bird, hero),
        "legs": (grow(legs, OVERLAP["legs"]) & now_bird, now),
        "body": (grow(body, OVERLAP["body"]) & now_bird, now),
    }
    out = Path(out_p)
    out.mkdir(parents=True, exist_ok=True)
    for n, (mk, src) in parts.items():
        rgba = np.zeros((h, w, 4), np.uint8)
        rgba[..., :3] = src
        rgba[..., 3] = mk * 255
        Image.fromarray(rgba).save(out / f"{n}.png")
        ys, xs = np.where(mk)
        print(f"{n:10s} px {int(mk.sum()):7d}  x {xs.min()}-{xs.max()}  y {ys.min()}-{ys.max()}")
    order = ["tail", "body", "legs", "wing_near", "head"]
    spread = {"head": (60, -60), "wing_near": (0, -140), "tail": (-80, 40), "legs": (0, 90)}

    def comp(offsets):
        c = Image.new("RGBA", (w, h), (20, 20, 26, 255))
        for n in order:
            p = Image.open(out / f"{n}.png")
            dx, dy = offsets.get(n, (0, 0))
            c.alpha_composite(p, (max(dx, 0), max(dy, 0)), (max(-dx, 0), max(-dy, 0)))
        return c.convert("RGB").crop((0, 240, w, 1000))

    sheet = Image.new("RGB", (2 * w, 760))
    sheet.paste(comp({}), (0, 0))
    sheet.paste(comp(spread), (w, 0))
    sheet.save(out / "preview.png")


if __name__ == "__main__":
    if len(sys.argv) != 5:
        sys.exit(__doc__)
    main(*sys.argv[1:])
