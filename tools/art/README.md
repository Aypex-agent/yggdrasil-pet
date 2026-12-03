# ygg-art

Turns ComfyUI output into the art directory `yggd` loads (format:
`docs/art-format.md`). Python, no GPU. Run from the repo root:

    uv run --project tools/art ygg-art <cmd> ...
    uv run --project tools/art pytest -q

## Commands

- `control --out PATH`: 1024x1024 ControlNet silhouette of a corvid (black on
  white, facing right, 16x raven units, feet at (512, 900)).
- `contact --out PATH IMG...`: labelled grid (1, 2, 3, ...) to pick candidates.
- `cutout --key '#ff00ff' --tol 60 --out DIR SHEET`: keys out every pixel within
  `tol` of the key colour (enclosed pockets too, e.g. between the legs), erodes
  the alpha 1 px, keeps 8-connected parts of 400 px or more, and writes
  `DIR/part_N.png` plus `DIR/parts.draft.json` (bounding boxes).
- `reduce --scale S [--palette PATH] IN_DIR OUT_DIR`: one box
  downscale, alpha cut at 128, nearest-colour quantise to the palette (no
  dithering). The reserved `eye` / `accent` colours become `*_eye.png` /
  `*_accent.png` masks, and the sprite keeps those pixels in their own palette
  colours (red eye, cyan accent), so the art shows them at rest: a pixel is masked
  when a quarter of it is the reserved colour, and a blob of 4+ source pixels
  that no pixel covers that well (an eye split over a cell corner) keeps one
  mask pixel where it covers most. Pixels near the cutout key are never taken
  for a reserved colour. `--palette` defaults to this package's `palette.json`,
  wherever you run from.
- `branch --cuts TIP_END,BASE_START --height 48 [--force] IN OUT_DIR`: slices the
  reduced branch, writes `seam_check.png` (middle tiled 3x) and `branch.json`
  (slices, perch and centreline). Fails (without `--force`) if the middle's first
  and last columns differ by more than 24 mean RGB, or if its derived centreline
  or perch differ by more than 2 px between x=0 and x=width. Both are reported.
  The tip cut must be at least one middle tile wide (`TIP_END >= BASE_START -
  TIP_END`); this fails even with `--force`.
- `palette --from IMG [IMG ...] --mask-key auto --n 14 --out palette.json`: derives
  the shared palette from the art. RGBA inputs use alpha; RGB inputs are keyed
  against the corner backdrop (`ygg_art/keying.py`, as `scripts/cut_by_seg.py`).
  Deterministic (seeded) k-means in Lab over pixels not within 50 RGB of the
  reserved `eye`/`accent`; entries `c00`..`c13` by luminance (`c00` aliased
  `dark`), plus `eye` and `accent`, which are kept 120+ from every other entry
  by pushing a too-close centre away (reported). Regenerate it after new art.
- `assemble --parts DIR [--scale 0.0625] [--feet X,Y] --out DIR`: turns a raven's
  five full-canvas cuts (`head`, `wing_near`, `tail`, `legs`, `body`.png) into
  packable art: one shared box downscale (via `reduce`), crop to each part's
  opaque box, `wing_far` (the near wing darkened to the two darkest non-reserved entries, offset
  -2,-1, no masks), integer origins and joint pivots from the overlap with the
  body (shoulder = front 30% of the wing overlap), z tail 0, wing_far 1, legs 2,
  body 3, head 4, wing_near 5, `beak_tip` from the head's right-most pixel, no accent mask right of the head's eye (the beak never glows), and
  `parts.json` (`{"raven": ...}`). `--feet` defaults to the mid of legs.png's
  bottom row (the control silhouette uses 512,900); the value used is printed.
- `pack (--raven DIR | --huginn DIR [--muninn DIR] | --muninn DIR) (--branch DIR | --no-branch) --out assets/art`:
  writes `parts.json`, validates it the way `crates/yggd/src/art.rs` does, and
  copies the PNGs (always as RGBA). `--raven` is one set both ravens share
  (files go under `raven/`); `--huginn` and `--muninn` give each its own art
  (under `huginn/` and `muninn/`; one alone leaves the other procedural).
  `--raven` together with either of the others is an error. `--no-branch` omits
  the branch section (yggd then draws it procedurally).

Polylines follow the art format: y is measured from the slice image's bottom
edge, upward negative (`y = row - image_height`), sampled every 4 px and ending
at x = width.

## Flow

1. `control` to make the silhouette; feed it to ComfyUI (workflows go in
   `tools/art/workflows/`, filled in by Task 8).
2. `contact` the candidates and choose.
3. `cutout` each chosen sheet, then name the parts and set pivots by editing
   the draft json into a raven `parts.json` (see below; `origin` and `pivot`
   are in raven units after `reduce`, not sheet pixels).
4. `reduce` the raven parts and the branch to the shared palette.
5. `branch` the reduced branch (check `seam_check.png`).
6. `pack` into `assets/art`; point `art_dir` at it or copy it to
   `~/.local/share/yggdrasil-pet/art`.

### The branch (scripts in `scripts/`)

The picked branch render (`source/branch_pick.png`, seed 5203) has only ~50 px
of steady limb at 1/5 scale, which tiles into an obvious rope across a wide
band. So the middle tile comes from a second render of a long straight limb:

1. `cut_branch.py source/branch_pick.png CUT.png` keys the pick (backdrop and
   drop shadow, flood-filled from the backdrop).
2. `workflows/branch_mid.json`: img2img (no ControlNet) from a 1536x384 strip
   that repeats the pick's steady section (pick columns 403-648, rows 240-624)
   on its backdrop colour; then `cut_branch.py --span MID.png MID_CUT.png`
   (per-column span keying: these renders' backdrop is close to the bark).
3. `compose_branch.py CUT.png MID_CUT.png --g0 120 --len 1400 --ref 648,300,1100,520 STRIP.png`
   matches the middle's bark to the pick's base, makes a seamless 1400 px tile
   and fades the pick's tip and base into it; it prints the `--cuts`.
4. `ygg-art reduce --scale 0.2 --palette palette_branch.json`, then `ygg-art
   branch --cuts ... --height 48`, then `limb_lines.py BRANCH_DIR` to re-derive
   the base's perch and centreline from the limb (not the twig tips).

`palette.json` is derived from both birds' part cuts and the keyed pick
(`palette --from source/{huginn,muninn}_parts/{head,body,tail,legs,wing_near}.png
CUT.png`). `palette_branch.json` is its bark subset (c02 c03 c05 c07 c08 c10,
plus the reserved eye/accent the format needs): the pick only uses those, and
the full set turns the middle's highlights into the birds' cyan.

To see a packed set whole: `YGGD_ART_CHECK_DIR=DIR YGGD_ART_CHECK_OUT=OUT cargo
test -p yggd band_check -- --ignored` renders the band (branch and both ravens)
at 640/950/1910 px, idle and thinking, at 1x and 3x.

### Raven units for `origin`, `pivot` and `beak_tip`

They are post-reduce raven units with the feet at the origin (facing right, y
up negative): take the sheet pixel position, multiply by the reduce scale `S`,
then subtract the feet position (also times `S`). For a sheet drawn like the
`control` silhouette (feet at sheet pixel (512, 900)) reduced at `S = 1/16`,
the feet are at (32, 56.25):

- the head (with the beak) was cut out with bbox `[624, 372, 368, 208]` (from
  `parts.draft.json`), so after `reduce` it is a 23x13 PNG and its `origin`
  (the PNG's top-left) is (624/16 − 32, 372/16 − 56.25) = (7, −33);
- the neck joint, the head's `pivot`, is at sheet pixel (688, 548):
  (43 − 32, 34.25 − 56.25) = (11, −22);
- the beak tip at sheet pixel (976, 500) gives `beak_tip` (29, −25).

Each raven directory given to `pack` holds the reduced PNGs plus a `parts.json`
with `{"raven": {"parts": [{name, file, origin, pivot, z, eye_mask, accent_mask}],
"beak_tip": [x, y]}}`, the files being relative to that directory. The branch
directory is the output of `branch`.

## Provenance

Record seeds, checkpoints, prompts and the chosen candidates in
`tools/art/generations.json` (filled in a later task). Generated images are not
committed.
