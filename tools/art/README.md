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
