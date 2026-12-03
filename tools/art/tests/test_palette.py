import json
import math
from pathlib import Path

import numpy as np
from PIL import Image

from ygg_art.cli import main
from ygg_art.palette_from_art import bird_pixels, derive_palette, write_palette

PAL = Path(__file__).resolve().parents[1] / "palette.json"
EYE, ACCENT = (0xFF, 0x00, 0x40), (0x00, 0xB8, 0xCC)


def load(path=PAL):
    return [(e["name"], tuple(int(e["hex"][i:i + 2], 16) for i in (1, 3, 5))) for e in json.loads(Path(path).read_text())]


def two_colour(tmp_path, name="vn.png", a=(110, 60, 150), b=(20, 30, 70)):
    im = np.zeros((40, 40, 4), dtype=np.uint8)
    im[:, :20] = (*a, 255)
    im[:, 20:] = (*b, 255)
    p = tmp_path / name
    Image.fromarray(im, "RGBA").save(p)
    return p


def test_palette_has_sixteen_named_entries():
    pal = load()
    assert [n for n, _ in pal] == [f"c{i:02d}" for i in range(14)] + ["eye", "accent"]
    assert dict(pal)["eye"] == EYE and dict(pal)["accent"] == ACCENT
    lum = [0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2] for _, c in pal[:14]]
    assert lum == sorted(lum)
    assert json.loads(PAL.read_text())[0].get("alias") == "dark"


def test_palette_reserved_far():
    pal = load()
    for name in ("eye", "accent"):
        c = dict(pal)[name]
        for n, o in pal:
            if n != name:
                assert math.dist(c, o) >= 120, (name, n)


def test_palette_keeps_a_purple():
    # The point of deriving from the art: a violet survives quantisation.
    assert any(r > g + 25 and b > g + 25 for _, (r, g, b) in load()[:14])


def test_derive_is_reproducible(tmp_path):
    p = two_colour(tmp_path)
    assert derive_palette([p], 4) == derive_palette([p], 4)


def test_violet_navy_image_gives_both_colours(tmp_path):
    p = two_colour(tmp_path)
    pal = derive_palette([p], 2)
    cols = [c for n, c in pal if n not in ("eye", "accent")]
    assert len(cols) == 2
    for want in ((110, 60, 150), (20, 30, 70)):
        assert min(math.dist(c, want) for c in cols) < 12


def test_pixels_near_reserved_do_not_pull_centres(tmp_path):
    im = np.zeros((40, 40, 4), dtype=np.uint8)
    im[:, :20] = (20, 30, 70, 255)
    im[:, 20:] = (*ACCENT, 255)  # a streak: that is the accent, not plumage
    p = tmp_path / "a.png"
    Image.fromarray(im, "RGBA").save(p)
    pal = derive_palette([p], 2)
    for n, c in pal:
        if n not in ("eye", "accent"):
            assert math.dist(c, ACCENT) >= 120


def test_centre_too_close_is_pushed_away_and_reported(tmp_path):
    im = np.zeros((40, 40, 4), dtype=np.uint8)
    im[:] = (20, 30, 70, 255)
    im[:8] = (40, 150, 170, 255)  # 100ish from accent: kept as plumage, centre too close
    p = tmp_path / "n.png"
    Image.fromarray(im, "RGBA").save(p)
    notes: list[str] = []
    pal = derive_palette([p], 2, notes=notes)
    assert notes and "accent" in notes[0]
    for n, c in pal:
        if n not in ("eye", "accent"):
            assert math.dist(c, ACCENT) >= 120


def test_rgb_input_is_keyed_against_corner_backdrop(tmp_path):
    im = np.zeros((40, 40, 3), dtype=np.uint8)
    im[:] = (200, 200, 200)
    im[10:30, 10:30] = (110, 60, 150)
    p = tmp_path / "rgb.png"
    Image.fromarray(im, "RGB").save(p)
    px = bird_pixels(p)
    assert px.shape == (400, 3) and (px == (110, 60, 150)).all()


def test_rgba_input_uses_alpha(tmp_path):
    im = np.zeros((10, 10, 4), dtype=np.uint8)
    im[:5] = (1, 2, 3, 255)
    im[5:] = (9, 9, 9, 100)
    p = tmp_path / "a.png"
    Image.fromarray(im, "RGBA").save(p)
    assert len(bird_pixels(p)) == 50


def test_write_palette_aliases_darkest(tmp_path):
    p = two_colour(tmp_path)
    out = tmp_path / "pal.json"
    write_palette(derive_palette([p], 2), out)
    doc = json.loads(out.read_text())
    assert doc[0]["name"] == "c00" and doc[0]["alias"] == "dark"


def test_cli_palette(tmp_path, capsys):
    p = two_colour(tmp_path)
    out = tmp_path / "pal.json"
    assert main(["palette", "--from", str(p), "--mask-key", "auto", "--n", "2", "--out", str(out)]) == 0
    assert len(json.loads(out.read_text())) == 4


def test_push_away_holds_after_rounding():
    # The palette stores integers, so the 120 rule must hold for the rounded colour.
    from ygg_art.palette_from_art import _push_away
    rng = np.random.default_rng(1)
    accent = (0, 184, 204)
    for _ in range(500):
        c = np.clip(np.array(accent) + rng.normal(0, 60, 3), 0, 255)
        out = tuple(int(round(v)) for v in _push_away(c, accent))
        assert math.dist(out, accent) >= 120, (tuple(c), out)
