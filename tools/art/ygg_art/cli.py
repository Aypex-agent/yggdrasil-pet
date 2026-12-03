"""Command line for the art pipeline: `ygg-art <cmd>`."""
from __future__ import annotations

import argparse
import sys

from .assemble import AssembleError, assemble
from .branch import SeamError, branch
from .common import KEY, KEY_TOL, PALETTE
from .contact import contact
from .control import control
from .cutout import cutout
from .pack import PackError, pack
from .palette_from_art import derive_palette, write_palette
from .reduce import reduce_dir


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="ygg-art")
    sub = ap.add_subparsers(dest="cmd", required=True)

    p = sub.add_parser("control", help="write the ControlNet silhouette")
    p.add_argument("--out", required=True)

    p = sub.add_parser("contact", help="labelled grid of candidate images")
    p.add_argument("--out", required=True)
    p.add_argument("images", nargs="+")

    p = sub.add_parser("cutout", help="key out the background and split parts")
    p.add_argument("--key", default=KEY)
    p.add_argument("--tol", type=float, default=KEY_TOL)
    p.add_argument("--out", required=True)
    p.add_argument("sheet")

    p = sub.add_parser("reduce", help="downscale and quantise to the palette")
    p.add_argument("--scale", type=float, required=True)
    p.add_argument("--palette", default=str(PALETTE))
    p.add_argument("in_dir")
    p.add_argument("out_dir")

    p = sub.add_parser("palette", help="derive the shared palette from art (k-means in Lab)")
    p.add_argument("--from", dest="sources", nargs="+", required=True, metavar="IMG",
                   help="RGBA cuts (alpha) or RGB images (keyed against the corner backdrop)")
    p.add_argument("--mask-key", choices=["auto"], default="auto")
    p.add_argument("--n", type=int, default=14, help="plumage colours (eye and accent are added)")
    p.add_argument("--out", required=True)

    p = sub.add_parser("assemble", help="reduce a raven's cut parts into packable sprites")
    p.add_argument("--parts", required=True, help="dir with head/wing_near/tail/legs/body.png")
    p.add_argument("--scale", type=float, default=1 / 16)
    p.add_argument("--feet", help="X,Y in source px (default: bottom row of legs.png)")
    p.add_argument("--palette", default=str(PALETTE))
    p.add_argument("--out", required=True)

    p = sub.add_parser("branch", help="slice the branch and derive its lines")
    p.add_argument("--cuts", required=True, help="TIP_END,BASE_START (x pixels)")
    p.add_argument("--height", type=int, default=48)
    p.add_argument("--force", action="store_true")
    p.add_argument("input")
    p.add_argument("out_dir")

    p = sub.add_parser("pack", help="write and validate the final art directory")
    p.add_argument("--raven", help="one raven set both ravens share")
    p.add_argument("--huginn", help="Huginn's own set (with --muninn; not with --raven)")
    p.add_argument("--muninn", help="Muninn's own set")
    p.add_argument("--branch", help="output of `branch` (or --no-branch)")
    p.add_argument("--no-branch", action="store_true", help="leave the branch out; yggd draws it procedurally")
    p.add_argument("--out", required=True)

    a = ap.parse_args(argv)
    try:
        if a.cmd == "control":
            control(a.out)
        elif a.cmd == "contact":
            contact(a.out, a.images)
        elif a.cmd == "cutout":
            parts = cutout(a.sheet, a.key, a.tol, a.out)
            print(f"{len(parts)} parts written to {a.out}")
        elif a.cmd == "reduce":
            done = reduce_dir(a.in_dir, a.out_dir, a.scale, a.palette)
            print(f"reduced {len(done)} images to {a.out_dir}")
        elif a.cmd == "palette":
            notes: list[str] = []
            pal = derive_palette(a.sources, a.n, notes=notes)
            write_palette(pal, a.out)
            for name, c in pal:
                print(f"  {name} #{c[0]:02x}{c[1]:02x}{c[2]:02x}")
            for note in notes:
                print(f"  adjusted: {note}")
            print(f"palette of {len(pal)} written to {a.out}")
        elif a.cmd == "assemble":
            feet = tuple(float(v) for v in a.feet.split(",")) if a.feet else None
            doc = assemble(a.parts, a.scale, a.out, feet=feet, palette=a.palette)["raven"]
            print(f"feet (source px): {doc['feet_source'][0]},{doc['feet_source'][1]}; scale {doc['scale']}")
            for q in doc["parts"]:
                print(f"  {q['name']}: origin {q['origin']} pivot {q['pivot']} z {q['z']}")
            print(f"  beak_tip {doc['beak_tip']}")
        elif a.cmd == "branch":
            tip, base = (int(v) for v in a.cuts.split(","))
            branch(a.input, a.out_dir, (tip, base), a.height, a.force)
        elif a.cmd == "pack":
            if (a.branch is None) == (not a.no_branch):
                raise PackError("give exactly one of --branch DIR or --no-branch")
            pack(a.raven, a.branch, a.out, huginn_dir=a.huginn, muninn_dir=a.muninn)
            print(f"art set written and validated: {a.out}")
    except (SeamError, PackError, AssembleError) as e:
        print(f"ygg-art {a.cmd}: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
