import json
from pathlib import Path

import numpy as np
import pytest
from PIL import Image

from ygg_art.assemble import assemble, find_feet

FIX = Path(__file__).resolve().parent / "fixtures" / "palette_test.json"
BODY = (76, 80, 94)  # plume_mid
HI = (96, 102, 118)  # plume_hi


def canvas():
    return np.zeros((64, 64, 4), dtype=np.uint8)


def fill(a, y0, y1, x0, x1, c):
    a[y0:y1, x0:x1] = (*c, 255)


def make_parts(tmp_path):
    """64x64 canvas, scale 0.25 (so 16x16 reduced), feet at source (32, 56)."""
    d = tmp_path / "parts"
    d.mkdir()
    body, head, wing, tail, legs = (canvas() for _ in range(5))
    fill(body, 20, 44, 16, 48, BODY)
    fill(head, 8, 28, 40, 60, HI)  # overlaps body at x 40..48, y 20..28
    fill(head, 14, 16, 58, 60, (255, 0, 64))  # eye
    fill(wing, 24, 40, 8, 40, HI)  # overlaps body x 16..40
    fill(tail, 32, 40, 0, 20, BODY)  # overlaps body x 16..20, y 32..40
    fill(legs, 40, 56, 28, 36, BODY)  # overlaps body y 40..44; bottom row 55
    for n, a in dict(body=body, head=head, wing_near=wing, tail=tail, legs=legs).items():
        Image.fromarray(a, "RGBA").save(d / f"{n}.png")
    return d


def run(tmp_path, **kw):
    out = tmp_path / "out"
    doc = assemble(make_parts(tmp_path), 0.25, out, palette=FIX, **kw)
    return out, doc["raven"], {p["name"]: p for p in doc["raven"]["parts"]}


def test_feet_found_from_legs(tmp_path):
    d = make_parts(tmp_path)
    assert find_feet(Image.open(d / "legs.png")) == (31.5, 55)


def test_origin_is_crop_top_left_relative_to_feet(tmp_path):
    out, _, p = run(tmp_path, feet=(32, 56))
    # feet at reduced (8, 14); body crop starts at reduced (4, 5)
    assert p["body"]["origin"] == [-4, -9]
    assert Image.open(out / p["body"]["file"]).size == (8, 6)
    assert p["head"]["origin"] == [2, -12]
    assert p["tail"]["origin"] == [-8, -6]


def test_z_order_and_six_parts(tmp_path):
    _, _, p = run(tmp_path, feet=(32, 56))
    assert {n: q["z"] for n, q in p.items()} == dict(tail=0, wing_far=1, legs=2, body=3, head=4, wing_near=5)


def test_pivots_from_overlap(tmp_path):
    _, _, p = run(tmp_path, feet=(32, 56))
    # head/body overlap: source x 40..47 (centre 43.5), y 20..27 (23.5) -> *0.25 - feet(8, 14)
    assert p["head"]["pivot"] == pytest.approx([3.0, -8.0], abs=0.01)
    # tail root: x 16..19 (17.5), y 32..39 (36)
    assert p["tail"]["pivot"] == pytest.approx([-3.5, -5.0], abs=0.01)
    # legs hip: x 28..35 (32), y 40..43 (41.5)
    assert p["legs"]["pivot"] == pytest.approx([0.0, -3.5], abs=0.01)
    # body centroid: x 32, y 32
    assert p["body"]["pivot"] == pytest.approx([0.0, -6.0], abs=0.01)


def test_wing_pivot_is_front_30_percent(tmp_path):
    _, _, p = run(tmp_path, feet=(32, 56))
    # overlap x 16..39; front 30% is x >= ~32.9, so x 33..39 (centre 36)
    assert p["wing_near"]["pivot"][0] == pytest.approx(36.5 * 0.25 - 8 + 0.0, abs=0.9)
    assert p["wing_near"]["pivot"][0] > 0.5


def test_far_wing_is_darkened_offset_and_maskless(tmp_path):
    out, _, p = run(tmp_path, feet=(32, 56))
    near, far = p["wing_near"], p["wing_far"]
    assert far["origin"] == [near["origin"][0] - 2, near["origin"][1] - 1]
    assert far["pivot"] == pytest.approx([near["pivot"][0] - 2, near["pivot"][1] - 1])
    assert far["eye_mask"] is None and far["accent_mask"] is None
    a = np.array(Image.open(out / far["file"]))
    n = np.array(Image.open(out / near["file"]))
    assert a.shape == n.shape
    assert (a[..., 3] == n[..., 3]).all()
    allowed = {(3, 4, 8), (76, 80, 94)}
    assert {tuple(int(v) for v in px) for px in a[a[..., 3] == 255][:, :3]} <= allowed
    # plume_hi (lum*0.6 ~ 60) is nearer plume_mid (~80) than dark (~4)
    assert {tuple(int(v) for v in px) for px in a[a[..., 3] == 255][:, :3]} == {(76, 80, 94)}


def test_far_wing_darkens_bright_to_dark_when_close(tmp_path):
    d = make_parts(tmp_path)
    w = np.array(Image.open(d / "wing_near.png"))
    w[24:40, 8:20] = (58, 60, 70, 255)  # feather_edge, lum*0.6 ~ 36 -> nearer dark? mid=80, dark=4: mid
    w[24:40, 8:12] = (3, 4, 8, 255)
    Image.fromarray(w, "RGBA").save(d / "wing_near.png")
    out = tmp_path / "o2"
    doc = assemble(d, 0.25, out, feet=(32, 56), palette=FIX)
    far = next(q for q in doc["raven"]["parts"] if q["name"] == "wing_far")
    a = np.array(Image.open(out / far["file"]))
    cols = {tuple(int(v) for v in px) for px in a[a[..., 3] == 255][:, :3]}
    assert (3, 4, 8) in cols


def test_masks_cropped_with_part_and_beak_tip(tmp_path):
    out, raven, p = run(tmp_path, feet=(32, 56))
    m = np.array(Image.open(out / p["head"]["eye_mask"]))
    h = np.array(Image.open(out / p["head"]["file"]))
    assert m.shape == h.shape and (m[..., 3] == 255).any()
    assert p["body"]["eye_mask"] is None
    # right-most head pixel is source x 59 (+0.5) -> 14.875 - 8
    assert raven["beak_tip"][0] == pytest.approx(59.5 * 0.25 - 8, abs=0.01)
    assert raven["beak_tip"][1] == pytest.approx(17.5 * 0.25 - 14, abs=1.5)


def test_parts_json_written_and_feet_default(tmp_path):
    out, _, _ = run(tmp_path)  # no feet: from legs
    doc = json.loads((out / "parts.json").read_text())
    assert set(doc) == {"raven"} and len(doc["raven"]["parts"]) == 6


def test_cli_assemble(tmp_path, capsys):
    from ygg_art.cli import main
    d = make_parts(tmp_path)
    out = tmp_path / "cli"
    assert main(["assemble", "--parts", str(d), "--scale", "0.25", "--feet", "32,56", "--palette", str(FIX), "--out", str(out)]) == 0
    assert "feet" in capsys.readouterr().out
    assert json.loads((out / "parts.json").read_text())["raven"]["parts"][0]["name"] == "tail"
    assert main(["assemble", "--parts", str(d), "--scale", "0.25", "--palette", str(FIX), "--out", str(tmp_path / "c2")]) == 0
    assert "31.5" in capsys.readouterr().out


def beak_head(tmp_path):
    """Head with an eye at source x 44..47 and a cyan beak highlight at x 52..57, plus a
    cyan throat streak left of the eye at x 34..37 (scale 0.25 -> reduced x 8..9 / 13..14 / 8..9)."""
    d = make_parts(tmp_path)
    h = np.array(Image.open(d / "head.png"))
    h[:] = 0
    fill(h, 8, 28, 32, 60, HI)
    fill(h, 12, 16, 44, 48, (255, 0, 64))      # eye
    fill(h, 16, 20, 52, 58, (0, 184, 204))     # beak highlight, right of the eye
    fill(h, 20, 24, 34, 38, (0, 184, 204))     # throat accent, left of the eye
    Image.fromarray(h, "RGBA").save(d / "head.png")
    return d


def test_no_accent_mask_right_of_eye_on_head(tmp_path):
    out = tmp_path / "o"
    doc = assemble(beak_head(tmp_path), 0.25, out, feet=(32, 56), palette=FIX)["raven"]
    head = next(p for p in doc["parts"] if p["name"] == "head")
    eye = np.array(Image.open(out / head["eye_mask"]))[..., 3] == 255
    acc = np.array(Image.open(out / head["accent_mask"]))[..., 3] == 255
    ex = np.nonzero(eye)[1].max()
    assert not acc[:, ex + 2:].any(), "beak accent must not glow"
    assert acc[:, :ex].any(), "throat accent left of the eye is kept"
    # Dropped pixels are plumage colours now, not a never-glowing cyan streak.
    sprite = np.array(Image.open(out / head["file"]))
    cyan = (sprite[..., :3] == (0, 184, 204)).all(-1) & (sprite[..., 3] == 255)
    assert not (cyan & ~acc).any()
    assert not (cyan[:, ex + 2:]).any()


def test_head_without_eye_keeps_its_accents(tmp_path):
    d = beak_head(tmp_path)
    h = np.array(Image.open(d / "head.png"))
    fill(h, 12, 16, 44, 48, HI)  # no eye
    Image.fromarray(h, "RGBA").save(d / "head.png")
    out = tmp_path / "o"
    doc = assemble(d, 0.25, out, feet=(32, 56), palette=FIX)["raven"]
    head = next(p for p in doc["parts"] if p["name"] == "head")
    assert head["accent_mask"] is not None
    assert (np.array(Image.open(out / head["accent_mask"]))[..., 3] == 255).sum() >= 2
