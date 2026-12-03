import json
from pathlib import Path

import numpy as np
from PIL import Image

from ygg_art.reduce import reduce_dir

PAL = Path(__file__).resolve().parents[1] / "palette.json"


def pal_rgb():
    return {tuple(int(e["hex"][i:i + 2], 16) for i in (1, 3, 5)): e["name"] for e in json.loads(PAL.read_text())}


def make(tmp_path):
    a = np.zeros((64, 64, 4), dtype=np.uint8)
    a[8:56, 8:56] = (70, 74, 90, 255)
    a[20:32, 20:32] = (255, 0, 64, 255)  # eye
    a[40:50, 12:22] = (0, 229, 255, 255)  # accent
    d = tmp_path / "in"
    d.mkdir()
    Image.fromarray(a, "RGBA").save(d / "head.png")
    out = tmp_path / "out"
    reduce_dir(d, out, 0.5, PAL)
    return out


def test_reduce_hard_alpha_and_palette(tmp_path):
    out = make(tmp_path)
    a = np.array(Image.open(out / "head.png"))
    assert a.shape[:2] == (32, 32)
    assert set(np.unique(a[..., 3])) <= {0, 255}
    pal = pal_rgb()
    for px in a[a[..., 3] == 255][:, :3]:
        assert tuple(int(v) for v in px) in pal


def test_reduce_masks_from_reserved(tmp_path):
    out = make(tmp_path)
    sprite = np.array(Image.open(out / "head.png"))
    eye = np.array(Image.open(out / "head_eye.png"))
    acc = np.array(Image.open(out / "head_accent.png"))
    assert eye.shape == sprite.shape == acc.shape
    assert eye[13, 13, 3] == 255 and acc[22, 8, 3] == 255
    assert eye[..., 3].sum() // 255 == 36 and acc[..., 3].sum() // 255 == 25
    assert tuple(sprite[13, 13]) == (3, 4, 8, 255)
    assert tuple(sprite[22, 8]) == (3, 4, 8, 255)
    pal = pal_rgb()
    assert "eye" not in {pal[tuple(int(v) for v in p[:3])] for p in sprite[sprite[..., 3] == 255]}
