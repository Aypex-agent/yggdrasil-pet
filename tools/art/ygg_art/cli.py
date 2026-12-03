"""Command line for the art pipeline: `ygg-art <cmd>`."""
from __future__ import annotations

import argparse
import sys

from .branch import SeamError, branch
from .common import KEY, KEY_TOL, PALETTE
from .contact import contact
from .control import control
from .cutout import cutout
from .pack import PackError, pack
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
    p.add_argument("--branch", required=True)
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
        elif a.cmd == "branch":
            tip, base = (int(v) for v in a.cuts.split(","))
            branch(a.input, a.out_dir, (tip, base), a.height, a.force)
        elif a.cmd == "pack":
            pack(a.raven, a.branch, a.out, huginn_dir=a.huginn, muninn_dir=a.muninn)
            print(f"art set written and validated: {a.out}")
    except (SeamError, PackError) as e:
        print(f"ygg-art {a.cmd}: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
