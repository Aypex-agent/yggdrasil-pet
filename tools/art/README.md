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
- `reduce --scale S [--palette tools/art/palette.json] IN_DIR OUT_DIR`: one box
  downscale, alpha cut at 128, nearest-colour quantise to the palette (no
  dithering). The reserved `eye` / `accent` colours become `*_eye.png` /
  `*_accent.png` masks and are painted `dark` in the sprite: a pixel is masked
  when a quarter of it is the reserved colour, and a blob of 4+ source pixels
  that no pixel covers that well (an eye split over a cell corner) keeps one
  mask pixel where it covers most. Pixels near the cutout key are never taken
  for a reserved colour.
- `branch --cuts TIP_END,BASE_START --height 48 [--force] IN OUT_DIR`: slices the
  reduced branch, writes `seam_check.png` (middle tiled 3x) and `branch.json`
  (slices, perch and centreline). Fails (without `--force`) if the middle's first
  and last columns differ by more than 24 mean RGB, or if its derived centreline
  or perch differ by more than 2 px between x=0 and x=width. Both are reported.
- `pack --raven DIR --branch DIR --out assets/art`: writes `parts.json`,
  validates it the way `crates/yggd/src/art.rs` does, and copies the PNGs
  (always as RGBA).

Polylines follow the art format: y is measured from the slice image's bottom
edge, upward negative (`y = row - image_height`), sampled every 4 px and ending
at x = width.

## Flow

1. `control` to make the silhouette; feed it to ComfyUI (workflows go in
   `tools/art/workflows/`, filled in by Task 8).
2. `contact` the candidates and choose.
3. `cutout` each chosen sheet, then name the parts and set pivots by editing
   the draft json into a raven `parts.json` (see below).
4. `reduce` the raven parts and the branch to the shared palette.
5. `branch` the reduced branch (check `seam_check.png`).
6. `pack` into `assets/art`; point `art_dir` at it or copy it to
   `~/.local/share/yggdrasil-pet/art`.

The raven directory given to `pack` holds the reduced PNGs plus a `parts.json`
with `{"raven": {"parts": [{name, file, origin, pivot, z, eye_mask, accent_mask}],
"beak_tip": [x, y]}}`, the files being relative to that directory. The branch
directory is the output of `branch`.

## Provenance

Record seeds, checkpoints, prompts and the chosen candidates in
`tools/art/generations.json` (filled in a later task). Generated images are not
committed.
