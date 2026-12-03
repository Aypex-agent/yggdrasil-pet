import json
from pathlib import Path

import numpy as np
from PIL import Image

from ygg_art.reduce import reduce_dir

PAL = Path(__file__).resolve().parent / "fixtures" / "palette_test.json"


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
    # The sprite keeps the masked pixels as their own palette colours.
    assert tuple(sprite[13, 13]) == (255, 0, 64, 255)
    assert tuple(sprite[22, 8]) == (0, 184, 204, 255)
    # Reserved colours appear only under a mask: blended strays go dark.
    pal = pal_rgb()
    masked = (eye[..., 3] == 255) | (acc[..., 3] == 255)
    stray = sprite[(sprite[..., 3] == 255) & ~masked]
    assert not {"eye", "accent"} & {pal[tuple(int(v) for v in p[:3])] for p in stray}
    for m, name in ((eye, "eye"), (acc, "accent")):
        assert {pal[tuple(int(v) for v in p[:3])] for p in sprite[m[..., 3] == 255]} == {name}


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
    assert tuple(sprite[1, 1]) == (255, 0, 64, 255)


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


def split_eye(tmp_path, scale_in, mask):
    a = np.zeros((64, 64, 4), dtype=np.uint8)
    a[:] = (76, 80, 94, 255)  # plume_mid
    a[mask] = (255, 0, 64, 255)
    d = tmp_path / "in"
    d.mkdir()
    Image.fromarray(a, "RGBA").save(d / "p.png")
    out = tmp_path / "out"
    reduce_dir(d, out, scale_in, PAL)
    return np.array(Image.open(out / "p.png")), np.array(Image.open(out / "p_eye.png"))


def test_reduce_round_eye_split_over_four_cells_survives(tmp_path):
    # A ~15 px round eye centred on the corner of four 16x16 cells (the
    # pipeline's 1/16 scale): each cell gets under a quarter of it.
    yy, xx = np.mgrid[0:64, 0:64]
    disc = (yy + 0.5 - 32) ** 2 + (xx + 0.5 - 32) ** 2 <= 7.5**2
    sprite, eye = split_eye(tmp_path, 1 / 16, disc)
    on = np.argwhere(eye[..., 3] == 255)
    assert len(on) == 1
    y, x = on[0]
    assert (y, x) in {(1, 1), (1, 2), (2, 1), (2, 2)}
    assert tuple(sprite[y, x]) == (255, 0, 64, 255)


def test_reduce_small_eye_split_over_four_cells_survives(tmp_path):
    # 6x6 eye centred on a 4-cell corner at 1/8: 9/64 of each cell.
    m = np.zeros((64, 64), dtype=bool)
    m[13:19, 13:19] = True
    sprite, eye = split_eye(tmp_path, 0.125, m)
    on = np.argwhere(eye[..., 3] == 255)
    assert len(on) == 1
    assert tuple(on[0]) in {(1, 1), (1, 2), (2, 1), (2, 2)}


def test_reduce_split_speck_below_minimum_is_dropped(tmp_path):
    # 3 px is under MIN_MASK_COMPONENT_PX: noise, not an eye.
    m = np.zeros((64, 64), dtype=bool)
    m[15, 15] = m[15, 16] = m[16, 15] = True
    _, eye = split_eye(tmp_path, 0.125, m)
    assert (eye[..., 3] == 255).sum() == 0


def test_reduce_default_palette_does_not_depend_on_cwd(tmp_path, monkeypatch):
    from ygg_art.cli import main

    a = np.zeros((16, 16, 4), dtype=np.uint8)
    a[:] = (76, 80, 94, 255)
    d = tmp_path / "in"
    d.mkdir()
    Image.fromarray(a, "RGBA").save(d / "p.png")
    monkeypatch.chdir(tmp_path)  # far from the repo root
    assert main(["reduce", "--scale", "0.5", str(d), str(tmp_path / "out")]) == 0
    assert (tmp_path / "out" / "p.png").exists()
