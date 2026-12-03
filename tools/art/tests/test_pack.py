import json

import numpy as np
import pytest
from PIL import Image

from ygg_art.cli import main
from ygg_art.pack import PackError, pack, validate

NAMES = ["tail", "wing_far", "legs", "body", "head", "wing_near"]


def png(path, w, h, mode="RGBA"):
    path.parent.mkdir(parents=True, exist_ok=True)
    Image.new(mode, (w, h), (10, 20, 30, 255) if mode == "RGBA" else (10, 20, 30)).save(path)


def raven_dir(tmp_path, name="rv", mask_size=(8, 6), beak=(29, -25)):
    rv = tmp_path / name
    parts = []
    for i, n in enumerate(NAMES):
        png(rv / f"{n}.png", 8, 6)
        parts.append({"name": n, "file": f"{n}.png", "origin": [-4, -10 + i], "pivot": [-2, -3], "z": i,
                      "eye_mask": None, "accent_mask": None})
    png(rv / "head_eye.png", *mask_size)
    parts[4]["eye_mask"] = "head_eye.png"
    (rv / "parts.json").write_text(json.dumps({"raven": {"parts": parts, "beak_tip": list(beak)}}))
    return rv


def inputs(tmp_path, mask_size=(8, 6)):
    rv = raven_dir(tmp_path, mask_size=mask_size)
    br = tmp_path / "br"
    doc = {"height": 48}
    for s, w in (("tip", 90), ("middle", 80), ("base", 50)):
        png(br / f"{s}.png", w, 48)
        doc[s] = {"file": f"{s}.png", "centreline": [[0, -20], [w, -22]], "perch": [[0, -40], [w, -41]]}
    (br / "branch.json").write_text(json.dumps(doc))
    return rv, br


def test_pack_roundtrip(tmp_path):
    rv, br = inputs(tmp_path)
    out = tmp_path / "art"
    pack(rv, br, out)
    doc = json.loads((out / "parts.json").read_text())
    assert doc["version"] == 1
    assert [p["name"] for p in doc["raven"]["parts"]] == NAMES
    head = doc["raven"]["parts"][4]
    assert head["file"] == "raven/head.png" and head["eye_mask"] == "raven/head_eye.png"
    assert head["accent_mask"] is None and doc["raven"]["beak_tip"] == [29, -25]
    assert doc["branch"]["height"] == 48
    assert doc["branch"]["middle"]["file"] == "branch/middle.png"
    assert doc["branch"]["base"]["perch"][-1] == [50, -41]
    for p in out.rglob("*.png"):
        assert Image.open(p).mode == "RGBA"
    validate(out)


def test_pack_makes_alpha_less_input_rgba(tmp_path):
    rv, br = inputs(tmp_path)
    png(rv / "body.png", 8, 6, mode="RGB")
    pack(rv, br, tmp_path / "art")
    assert Image.open(tmp_path / "art/raven/body.png").mode == "RGBA"


@pytest.mark.parametrize("edit,msg", [
    (lambda d: d["raven"]["parts"].pop(), "exactly"),
    (lambda d: d["raven"]["parts"][1].update(z=0), "unique"),
    (lambda d: d["raven"]["parts"][0].update(file="../x.png"), "inside"),
    (lambda d: d["branch"].update(height=97), "outside"),
    (lambda d: d["branch"]["tip"].update(perch=[[0, 1]]), "at least 2"),
    (lambda d: d["branch"]["tip"].update(perch=[[0, 1], [10, 1]]), "span"),
    (lambda d: d["branch"]["tip"].update(perch=[[0, 1], [0, 1], [90, 1]]), "increasing"),
    (lambda d: d["raven"]["parts"][4].update(eye_mask="raven/tail.png"), "but the part"),
])
def test_validate_rejects(tmp_path, edit, msg):
    rv, br = inputs(tmp_path)
    out = tmp_path / "art"
    pack(rv, br, out)
    doc = json.loads((out / "parts.json").read_text())
    for p in doc["raven"]["parts"]:
        p["file"] = p["file"] if p["file"].startswith("raven/") else p["file"]
    edit(doc)
    (out / "parts.json").write_text(json.dumps(doc))
    if msg == "but the part":
        png(out / "raven/tail.png", 3, 3)
    with pytest.raises(PackError, match=msg):
        validate(out)


def test_pack_rejects_mask_size_mismatch(tmp_path):
    rv, br = inputs(tmp_path, mask_size=(3, 3))
    with pytest.raises(PackError, match="but the part"):
        pack(rv, br, tmp_path / "art")


def test_pack_rejects_tip_narrower_than_middle(tmp_path):
    rv, br = inputs(tmp_path)
    doc = json.loads((br / "branch.json").read_text())
    png(br / "tip.png", 70, 48)
    doc["tip"].update(centreline=[[0, -20], [70, -22]], perch=[[0, -40], [70, -41]])
    (br / "branch.json").write_text(json.dumps(doc))
    with pytest.raises(PackError, match=r"tip \(70 px\) .* middle \(80 px\)"):
        pack(rv, br, tmp_path / "art")


def per_raven(tmp_path, **kw):
    rv, br = inputs(tmp_path)
    hu = raven_dir(tmp_path, "hu", beak=(31, -26))
    mu = raven_dir(tmp_path, "mu", beak=(33, -27))
    out = tmp_path / "art"
    pack(None, br, out, huginn_dir=hu, muninn_dir=mu, **kw)
    return out


def test_pack_per_raven_roundtrip(tmp_path):
    out = per_raven(tmp_path)
    doc = json.loads((out / "parts.json").read_text())
    assert "raven" not in doc
    assert doc["huginn"]["beak_tip"] == [31, -26] and doc["muninn"]["beak_tip"] == [33, -27]
    assert doc["huginn"]["parts"][4]["file"] == "huginn/head.png"
    assert doc["muninn"]["parts"][4]["eye_mask"] == "muninn/head_eye.png"
    assert (out / "huginn/head.png").is_file() and (out / "muninn/head.png").is_file()
    validate(out)


def test_pack_one_raven_only_is_valid(tmp_path):
    rv, br = inputs(tmp_path)
    out = tmp_path / "art"
    pack(None, br, out, huginn_dir=rv)
    doc = json.loads((out / "parts.json").read_text())
    assert "huginn" in doc and "muninn" not in doc and "raven" not in doc
    validate(out)


def test_pack_raven_with_per_raven_is_an_error(tmp_path):
    rv, br = inputs(tmp_path)
    with pytest.raises(PackError, match="--raven"):
        pack(rv, br, tmp_path / "art", huginn_dir=rv, muninn_dir=rv)
    with pytest.raises(PackError, match="--raven"):
        pack(rv, br, tmp_path / "art2", muninn_dir=rv)


def test_pack_needs_some_raven(tmp_path):
    _, br = inputs(tmp_path)
    with pytest.raises(PackError, match="--raven"):
        pack(None, br, tmp_path / "art")


def test_validate_rejects_raven_beside_per_raven(tmp_path):
    out = per_raven(tmp_path)
    doc = json.loads((out / "parts.json").read_text())
    doc["raven"] = doc["huginn"]
    (out / "parts.json").write_text(json.dumps(doc))
    with pytest.raises(PackError, match="raven.*huginn"):
        validate(out)


def test_validate_checks_each_raven_independently(tmp_path):
    out = per_raven(tmp_path)
    doc = json.loads((out / "parts.json").read_text())
    doc["muninn"]["parts"].pop()
    (out / "parts.json").write_text(json.dumps(doc))
    with pytest.raises(PackError, match="muninn.*exactly"):
        validate(out)


def test_cli_pack_per_raven_and_conflict(tmp_path, capsys):
    rv, br = inputs(tmp_path)
    hu = raven_dir(tmp_path, "hu")
    mu = raven_dir(tmp_path, "mu")
    out = tmp_path / "art"
    assert main(["pack", "--huginn", str(hu), "--muninn", str(mu), "--branch", str(br), "--out", str(out)]) == 0
    validate(out)
    assert main(["pack", "--raven", str(rv), "--huginn", str(hu), "--branch", str(br), "--out", str(tmp_path / "x")]) == 1
    assert "--raven" in capsys.readouterr().err


def test_pack_without_branch_is_valid(tmp_path):
    rv, _ = inputs(tmp_path)
    hu = raven_dir(tmp_path, "hu")
    out = tmp_path / "art"
    assert main(["pack", "--huginn", str(hu), "--no-branch", "--out", str(out)]) == 0
    doc = json.loads((out / "parts.json").read_text())
    assert "branch" not in doc and "huginn" in doc
    validate(out)
    assert not (out / "branch").exists()


def test_cli_pack_needs_branch_or_no_branch(tmp_path, capsys):
    hu = raven_dir(tmp_path, "hu")
    assert main(["pack", "--huginn", str(hu), "--out", str(tmp_path / "x")]) == 1
    assert "--branch" in capsys.readouterr().err
