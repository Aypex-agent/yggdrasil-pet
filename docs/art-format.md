# Art set format

An art set is a directory holding `parts.json` and the PNG files it names
(paths are relative to the directory and may not leave it). `yggd` looks for it
at the config `art_dir`, then `$XDG_DATA_HOME/yggdrasil-pet/art`, then
`~/.local/share/yggdrasil-pet/art`, and uses the first that exists. The raven
and branch halves load independently, and so does each raven; a half that fails
validation logs `yggd: art <dir>: <reason>; using procedural <raven|huginn|muninn|branch>`
once and is drawn procedurally.

```json
{ "version": 1,
  "raven": { "parts": [ { "name": "tail", "file": "raven/tail.png", "origin": [-24, -16], "pivot": [-12, -6], "z": 0,
                          "eye_mask": null, "accent_mask": null } ],
             "beak_tip": [29, -25] },
  "branch": { "height": 48,
              "tip":    { "file": "branch/tip.png",    "centreline": [[0, 26], [40, 24]], "perch": [[0, 8], [40, 4]] },
              "middle": { "file": "branch/middle.png", "centreline": [...], "perch": [...] },
              "base":   { "file": "branch/base.png",   "centreline": [...], "perch": [...] } } }
```

Per-raven art: instead of `"raven"`, give `"huginn"` and `"muninn"` objects of
the same shape (`parts`, `beak_tip`). `"raven"` stays valid and means both
ravens share one set; it must not appear together with `"huginn"` or
`"muninn"` (the raven half is then procedural, with a log line). If only one of
the two is present, the other raven is procedural, with one log line saying
which. Each raven validates on its own, by the rules below. The summons raven
is Huginn, so it uses Huginn's art.

## Coordinates

All raven coordinates are in raven units (1 unit = 1 px at perch scale), facing
right, with the feet at the origin and y up negative.

## Raven

- Exactly six parts, by `name`: `tail`, `wing_far`, `legs`, `body`, `head`,
  `wing_near`. Each `z` is an integer and unique; parts draw in ascending `z`.
- `origin` is where the PNG's top-left sits at rest. `pivot` is the joint the
  part rotates about.
- `eye_mask` and `accent_mask` are `null` or a PNG the same size as the part;
  alpha 255 marks a mask pixel. The part PNG keeps those pixels in their own
  colours (a red eye, cyan accents), and a raven at rest shows exactly the
  art. When the raven is active, its theme colour (Huginn's or Muninn's active
  colour) floods the mask pixels at an opacity equal to the glow, with a
  phosphor halo of the same colour 1 and 2 raven units out around them (0.45
  and 0.2 of the glow), which may spill outside the silhouette.
- `beak_tip` is the beak's tip at rest.

## Branch

- `height` is a number in `1..=96`.
- `tip`, `middle` and `base` are slices. Slice y is measured from the slice
  image's bottom edge, upward negative. Slices sit on the band's bottom, so the
  base may be taller than `height`.
- The `tip` image must be at least as wide as the `middle` image. The layout
  right-aligns the base, tiles whole middles leftward and ends the left in the
  tip, so a tip always shows once a whole tile fits left of the base; a narrower
  tip would pop in and out as the width changes.
- `centreline` and `perch` are polylines in slice-local x: at least 2 points,
  x strictly increasing, first x <= 0 and last x >= the slice image width.

## Validation

A failing check drops that half (or, per raven, that raven): wrong set of part names, duplicate `z`, a
missing or unloadable file, a mask whose size differs from its part, a bad
polyline, a `tip` image narrower than the `middle`, or `height` out of range. An unreadable `parts.json` or a `version`
other than 1 drops both. `"raven"` beside `"huginn"`/`"muninn"` drops the ravens.
