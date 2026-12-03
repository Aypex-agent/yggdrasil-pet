import json
import math
from pathlib import Path

PAL = Path(__file__).resolve().parents[1] / "palette.json"


def load():
    out = []
    for e in json.loads(PAL.read_text()):
        h = e["hex"].lstrip("#")
        out.append((e["name"], tuple(int(h[i:i + 2], 16) for i in (0, 2, 4))))
    return out


def test_palette_order_and_pinned():
    pal = dict(load())
    assert [n for n, _ in load()] == ["dark", "feather_edge", "plume_mid", "plume_hi", "beak", "eye",
                                       "accent", "bark_dark", "bark_mid", "bark_hi", "knot", "moss"]
    assert pal["dark"] == (0x03, 0x04, 0x08)
    assert pal["feather_edge"] == (0x3A, 0x3C, 0x46)
    assert pal["bark_dark"] == (0x05, 0x07, 0x0D)
    assert pal["bark_mid"] == (0x1F, 0x27, 0x3F)
    assert pal["eye"] == (0xFF, 0x00, 0x40) and pal["accent"] == (0x00, 0xE5, 0xFF)


def test_palette_reserved_far():
    pal = load()
    for name in ("eye", "accent"):
        c = dict(pal)[name]
        for n, o in pal:
            if n != name:
                assert math.dist(c, o) >= 120, (name, n)


def test_palette_unpinned_are_tints_of_neighbours():
    p = dict(load())
    near = {"plume_mid": "feather_edge", "plume_hi": "plume_mid", "beak": "plume_mid",
            "bark_hi": "bark_mid", "knot": "bark_mid", "moss": "bark_mid"}
    for n, nb in near.items():
        assert math.dist(p[n], p[nb]) <= 40, n
