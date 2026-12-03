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


def dot_sheet(tmp_path, scale_in, dots):
    a = np.zeros((64, 64, 4), dtype=np.uint8)
    a[:] = (76, 80, 94, 255)  # plume_mid
    for x, y, n, c in dots:
        a[y:y + n, x:x + n] = (*c, 255)
    d = tmp_path / "in"
    d.mkdir()
    Image.fromarray(a, "RGBA").save(d / "p.png")
    out = tmp_path / "out"
    reduce_dir(d, out, scale_in, PAL)
    return np.array(Image.open(out / "p.png")), np.array(Image.open(out / "p_eye.png"))


def test_reduce_small_misaligned_eye_survives(tmp_path):
    # 5x5 eye at an odd offset, 1/8 scale: blends to a near-plume colour, still masked.
    sprite, eye = dot_sheet(tmp_path, 0.125, [(9, 11, 5, (255, 0, 64))])
    assert eye[1, 1, 3] == 255 and (eye[..., 3] == 255).sum() == 1
    assert tuple(sprite[1, 1]) == (3, 4, 8, 255)


def test_reduce_stray_pixel_is_not_a_mask(tmp_path):
    sprite, eye = dot_sheet(tmp_path, 0.125, [(9, 11, 1, (255, 0, 64))])
    assert (eye[..., 3] == 255).sum() == 0
    assert tuple(sprite[1, 1]) == (76, 80, 94, 255)


def test_reduce_near_key_is_not_an_eye(tmp_path):
    # Key-coloured strays that escaped the cutout: magenta's nearest palette
    # entry is `eye`, but it must not glow.
    a = np.zeros((64, 64, 4), dtype=np.uint8)
    a[:] = (76, 80, 94, 255)  # plume_mid
    a[10, 10] = (255, 0, 255, 255)  # one pixel: a quarter of a 2x2 cell
    a[40:48, 40:48] = (245, 10, 250, 255)  # a whole cell, near the key
    d = tmp_path / "in"
    d.mkdir()
    Image.fromarray(a, "RGBA").save(d / "p.png")
    out = tmp_path / "out"
    reduce_dir(d, out, 0.5, PAL)
    eye = np.array(Image.open(out / "p_eye.png"))
    assert (eye[..., 3] == 255).sum() == 0
