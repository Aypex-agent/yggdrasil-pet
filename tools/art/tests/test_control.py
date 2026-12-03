from PIL import Image

from ygg_art.cli import main
from ygg_art.control import FEET, JOINTS, SCALE


def at(img, p):
    return img.getpixel((round(FEET[0] + p[0] * SCALE), round(FEET[1] + p[1] * SCALE)))


def test_control_joints(tmp_path):
    out = tmp_path / "c.png"
    assert main(["control", "--out", str(out)]) == 0
    img = Image.open(out).convert("L")
    assert img.size == (1024, 1024)
    for name in ("neck", "shoulder", "hip", "feet"):
        assert at(img, JOINTS[name]) < 128, name
    assert at(img, (0, -60)) == 255 and at(img, (30, 0)) == 255
