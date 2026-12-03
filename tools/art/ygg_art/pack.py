"""Assemble and validate the final art directory (mirrors crates/yggd/src/art.rs)."""
from __future__ import annotations

import json
from pathlib import Path, PurePosixPath

from PIL import Image

RAVEN_PARTS = ["tail", "wing_far", "legs", "body", "head", "wing_near"]


class PackError(Exception):
    pass


def _png(root: Path, rel: str) -> Image.Image:
    p = PurePosixPath(rel)
    if p.is_absolute() or ".." in p.parts:
        raise PackError(f"{rel}: path must stay inside the art directory")
    try:
        im = Image.open(root / rel)
        im.load()
    except Exception as e:  # noqa: BLE001
        raise PackError(f"{rel}: {e}") from e
    if im.mode != "RGBA":
        raise PackError(f"{rel}: PNG has no alpha channel")
    return im


def _pair(v, what: str) -> tuple[float, float]:
    ok = (isinstance(v, list) and len(v) == 2
          and all(isinstance(n, (int, float)) and not isinstance(n, bool) for n in v))
    if not ok:
        raise PackError(f"{what}: expected [x, y]")
    return float(v[0]), float(v[1])


def _polyline(v, what: str, width: float) -> None:
    if not isinstance(v, list):
        raise PackError(f"{what}: expected an array")
    pts = [_pair(p, what) for p in v]
    if len(pts) < 2:
        raise PackError(f"{what}: needs at least 2 points")
    if any(b[0] <= a[0] for a, b in zip(pts, pts[1:])):
        raise PackError(f"{what}: x must be strictly increasing")
    if pts[0][0] > 0 or pts[-1][0] < width:
        raise PackError(f"{what}: must span the slice width 0..{width}")


def _validate_raven(root: Path, raven: dict, label: str) -> None:
    parts = raven.get("parts")
    if not isinstance(parts, list):
        raise PackError(f"{label}.parts: expected an array")
    for p in parts:
        name = p.get("name")
        if not isinstance(p.get("z"), int) or isinstance(p.get("z"), bool):
            raise PackError(f"{name}: z must be an integer")
        _pair(p.get("origin"), f"{name}.origin")
        _pair(p.get("pivot"), f"{name}.pivot")
        im = _png(root, p.get("file", ""))
        for key in ("eye_mask", "accent_mask"):
            m = p.get(key)
            if m is None:
                continue
            if not isinstance(m, str):
                raise PackError(f"{name}.{key}: expected a file name or null")
            mi = _png(root, m)
            if mi.size != im.size:
                raise PackError(f"{name}.{key}: {mi.size} but the part is {im.size}")
    if sorted(p.get("name") for p in parts) != sorted(RAVEN_PARTS):
        raise PackError(f"{label} parts must be exactly {RAVEN_PARTS}")
    zs = [p["z"] for p in parts]
    if len(set(zs)) != len(zs):
        raise PackError(f"{label} part z values must be unique")
    _pair(raven.get("beak_tip"), f"{label}.beak_tip")


def validate(root: str | Path) -> None:
    root = Path(root)
    try:
        doc = json.loads((root / "parts.json").read_text())
    except Exception as e:  # noqa: BLE001
        raise PackError(f"parts.json: {e}") from e
    if doc.get("version") != 1:
        raise PackError(f"parts.json: unsupported version {doc.get('version')!r}")
    if "raven" in doc and ("huginn" in doc or "muninn" in doc):
        raise PackError('"raven" cannot be combined with "huginn"/"muninn": use one shared set or two')
    for key in ("raven", "huginn", "muninn"):
        if key in doc:
            _validate_raven(root, doc[key] or {}, key)
    if "branch" not in doc:  # a raven-only set: the loader draws the branch procedurally
        return
    br = doc.get("branch") or {}
    h = br.get("height")
    if not isinstance(h, (int, float)) or isinstance(h, bool):
        raise PackError("branch.height: expected a number")
    if not 1 <= h <= 96:
        raise PackError(f"branch.height {h} outside 1..=96")
    widths: dict[str, int] = {}
    for s in ("tip", "middle", "base"):
        v = br.get(s)
        if not isinstance(v, dict):
            raise PackError(f"branch.{s}: missing")
        im = _png(root, v.get("file", ""))
        widths[s] = im.width
        for line in ("centreline", "perch"):
            _polyline(v.get(line), f"branch.{s}.{line}", float(im.width))
    if widths["tip"] < widths["middle"]:
        raise PackError(f"branch.tip: tip ({widths['tip']} px) is narrower than the middle ({widths['middle']} px); "
                        "the tip must be at least as wide")


def _copy_rgba(src: Path, dst: Path) -> None:
    dst.parent.mkdir(parents=True, exist_ok=True)
    Image.open(src).convert("RGBA").save(dst)


def _pack_raven(raven_dir: Path, out: Path, sub: str) -> dict:
    """Copy one raven's PNGs to OUT/SUB and return its manifest section."""
    rv = json.loads((raven_dir / "parts.json").read_text())
    rv = rv.get("raven", rv)
    parts = []
    for p in rv["parts"]:
        q = dict(p)
        for key in ("file", "eye_mask", "accent_mask"):
            rel = p.get(key)
            if rel is None:
                q[key] = None
                continue
            r = PurePosixPath(rel)
            if r.is_absolute() or ".." in r.parts:
                raise PackError(f"{rel}: path must stay inside the raven directory")
            _copy_rgba(raven_dir / rel, out / sub / rel)
            q[key] = f"{sub}/{rel}"
        parts.append(q)
    return {"parts": parts, "beak_tip": rv["beak_tip"]}


def pack(raven_dir: str | Path | None, branch_dir: str | Path | None, out: str | Path, *,
         huginn_dir: str | Path | None = None, muninn_dir: str | Path | None = None) -> None:
    """Each raven directory holds parts.json (parts, beak_tip; file paths
    relative to it) and the PNGs. RAVEN_DIR is one set both ravens share;
    HUGINN_DIR and/or MUNINN_DIR give each its own art (a missing one is
    drawn procedurally). The two styles cannot be mixed. BRANCH_DIR holds
    branch.json from `branch`; None leaves the branch out (procedural)."""
    if raven_dir is not None and (huginn_dir is not None or muninn_dir is not None):
        raise PackError("--raven cannot be combined with --huginn/--muninn")
    if raven_dir is None and huginn_dir is None and muninn_dir is None:
        raise PackError("give --raven (shared) or --huginn and/or --muninn")
    out = Path(out)
    doc: dict = {"version": 1}
    for key, d in (("raven", raven_dir), ("huginn", huginn_dir), ("muninn", muninn_dir)):
        if d is not None:
            doc[key] = _pack_raven(Path(d), out, key)
    if branch_dir is not None:
        branch_dir = Path(branch_dir)
        br = json.loads((branch_dir / "branch.json").read_text())
        doc["branch"] = {"height": br["height"]}
        for s in ("tip", "middle", "base"):
            _copy_rgba(branch_dir / br[s]["file"], out / "branch" / br[s]["file"])
            doc["branch"][s] = {**br[s], "file": f"branch/{br[s]['file']}"}
    out.mkdir(parents=True, exist_ok=True)
    (out / "parts.json").write_text(json.dumps(doc, indent=2) + "\n")
    validate(out)
