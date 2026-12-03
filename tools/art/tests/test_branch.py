import json

import numpy as np
import pytest
from PIL import Image

from ygg_art.branch import SeamError, branch

H = 48


def band(width, top, bottom, colour):
    """top/bottom: functions column -> row; colour: function column -> rgb."""
    a = np.zeros((H, width, 4), dtype=np.uint8)
    for x in range(width):
        t, b = int(top(x)), int(bottom(x))
        a[t:b + 1, x] = (*colour(x), 255)
    return a


def save(tmp_path, a):
    p = tmp_path / "branch.png"
    Image.fromarray(a, "RGBA").save(p)
    return p


def flat_colour(x):
    return (30, 40, 70)


def test_branch_seam_check(tmp_path):
    ok = band(300, lambda x: 10, lambda x: 40, flat_colour)
    out = tmp_path / "ok"
    rep = branch(save(tmp_path, ok), out, (110, 220), H)
    assert rep["seam_error"] <= 24 and (out / "seam_check.png").exists()
    assert Image.open(out / "seam_check.png").size == (110 * 3, H)

    # Middle (x 110..220) whose first and last columns differ strongly in colour.
    bad = band(300, lambda x: 10, lambda x: 40, lambda x: (20, 20, 20) if x < 165 else (200, 200, 200))
    with pytest.raises(SeamError):
        branch(save(tmp_path, bad), tmp_path / "bad", (110, 220), H)
    branch(save(tmp_path, bad), tmp_path / "forced", (110, 220), H, force=True)
    assert (tmp_path / "forced" / "branch.json").exists()


def test_branch_rejects_short_tip_cut(tmp_path):
    a = band(300, lambda x: 10, lambda x: 40, flat_colour)
    for force in (False, True):
        with pytest.raises(SeamError, match=r"tip \(60 px\) .* middle \(180 px\)"):
            branch(save(tmp_path, a), tmp_path / "o", (60, 240), H, force=force)
    assert not (tmp_path / "o" / "branch.json").exists()


def test_branch_rejects_matching_columns_but_mismatched_line_ends(tmp_path):
    # Same colour at both edge columns, but the branch climbs 10 px across the middle.
    a = band(300, lambda x: 10 + 10 * (x - 110) // 110 if 110 <= x < 220 else 10,
             lambda x: 40, flat_colour)
    a[..., :3] = (30, 40, 70)
    with pytest.raises(SeamError, match="line ends"):
        branch(save(tmp_path, a), tmp_path / "o", (110, 220), H)
    branch(save(tmp_path, a), tmp_path / "f", (110, 220), H, force=True)


def test_branch_lines(tmp_path):
    # Sloped: top edge row = 10 + x // 20, centre follows with 20 px thickness.
    a = band(300, lambda x: 10 + x // 20, lambda x: 10 + x // 20 + 19, flat_colour)
    out = tmp_path / "o"
    branch(save(tmp_path, a), out, (100, 200), H, force=True)
    doc = json.loads((out / "branch.json").read_text())
    assert doc["height"] == H
    for name, x0, w in (("tip", 0, 100), ("middle", 100, 100), ("base", 200, 100)):
        s = doc[name]
        assert s["perch"][0][0] == 0 and s["perch"][-1][0] == w
        assert all(b[0] > a_[0] for a_, b in zip(s["perch"], s["perch"][1:]))
        for x, y in s["perch"][:-1]:
            assert abs(y - ((10 + (x0 + x) // 20) - H)) <= 1
        for x, y in s["centreline"][:-1]:
            assert abs(y - ((10 + (x0 + x) // 20 + 9.5) - H)) <= 1
        assert all(y < 0 for _, y in s["perch"])
