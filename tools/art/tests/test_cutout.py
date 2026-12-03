import json

import numpy as np
from PIL import Image

from ygg_art.cutout import cutout

BOXES = [(20, 20, 60, 50, (200, 30, 30)), (120, 60, 70, 40, (30, 200, 30)), (220, 120, 50, 60, (30, 30, 200))]


def sheet(noise=0):
    a = np.zeros((200, 300, 3), dtype=np.int16)
    a[:] = (255, 0, 255)
    for x, y, w, h, c in BOXES:
        a[y:y + h, x:x + w] = c
    if noise:
        rng = np.random.default_rng(1)
        n = rng.integers(-noise, noise + 1, a.shape)
        bg = (a == (255, 0, 255)).all(axis=2)
        a[bg] += n[bg]
    return Image.fromarray(np.clip(a, 0, 255).astype(np.uint8))


def run(tmp_path, img):
    src = tmp_path / "s.png"
    img.save(src)
    out = tmp_path / "out"
    cutout(src, "#ff00ff", 60, out)
    return out


def check(out):
    draft = json.loads((out / "parts.draft.json").read_text())
    assert len(draft) == 3
    got = sorted(tuple(p["bbox"]) for p in draft)
    # 1 px erosion shrinks each box by one on every side.
    want = sorted((x + 1, y + 1, w - 2, h - 2) for x, y, w, h, _ in BOXES)
    assert got == want
    for p in draft:
        a = np.array(Image.open(out / p["file"]).convert("RGBA")).astype(int)
        op = a[..., 3] == 255
        assert op.any()
        assert not ((a[..., 0] > 200) & (a[..., 1] < 60) & (a[..., 2] > 200) & op).any()


def test_cutout_splits_three_blobs(tmp_path):
    check(run(tmp_path, sheet()))


def test_cutout_tolerates_jpeg_noise(tmp_path):
    check(run(tmp_path, sheet(noise=20)))


def test_cutout_keys_enclosed_pockets(tmp_path):
    # A part with a key-coloured hole inside it (between legs, between primaries).
    a = np.zeros((120, 160, 3), dtype=np.uint8)
    a[:] = (255, 0, 255)
    a[20:100, 30:130] = (60, 60, 70)
    a[50:70, 70:90] = (250, 6, 248)  # enclosed, near the key
    src = tmp_path / "s.png"
    Image.fromarray(a).save(src)
    out = tmp_path / "out"
    parts = cutout(src, "#ff00ff", 60, out)
    assert len(parts) == 1
    x0, y0, _, _ = parts[0]["bbox"]
    p = np.array(Image.open(out / parts[0]["file"]).convert("RGBA"))
    hole = p[50 - y0:70 - y0, 70 - x0:90 - x0, 3]
    assert (hole == 0).all()
    # The body around it stays (minus the 1 px erosion at every edge).
    assert p[30 - y0, 40 - x0, 3] == 255
