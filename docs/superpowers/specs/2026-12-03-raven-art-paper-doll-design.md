# Raven art (paper-doll): design addendum

Date: 2026-12-03. Status: APPROVED by the user on 2026-12-03. It extends `2026-12-02-yggdrasil-pet-design.md`, whose non-goal "final pixel art" this design now takes on.

## Intent

Replace the placeholder polygon ravens and branch with art generated locally in ComfyUI. Keep the animation the user already likes, as they said on 2026-12-03: "movement and hopping about, wing flaps … all good", and the peek and flyby are "fantastic". The art changes; the choreography doesn't.

Feedback to fix: the placeholders "looked kinda like pigeons". The new ravens must read unmistakably as corvids at 40–56 px. That means:
- a heavy, deep, slightly hooked beak;
- a flat crown;
- shaggy throat hackles;
- a long wedge-shaped tail;
- long primary feathers that read as "fingers" when the wings open.

Pixel art at the final size, as the user's original request said ("final detailed pixel art").

**The branch (the user's direction, 2026-12-03):**
- **Shape:** asymmetric and organic, a gnarled, ancient-looking limb. It is thick and wide at the right-hand end and tapers quickly to a limb that fits the bottom half of the band. It need not be uniform along its length; lean into the gnarled look as much as the art wants.
- **Band:** the branch in the bottom half and the top half open for the ravens to move and take off (the user's 40/40 was a rough figure). So the band stays `pad` = 96, split half and half (48 px of branch, 48 px open), and the thick base at the far right may rise into the open space.
- **Keep the current look on top:** the colouring and texture of the test branch, plus the procedural cyber layer, all drawn over the organic art: periodic runes, energy shimmers and flashes running the length of the branch. That cyber layer is the tie-in to the cybr theme.


## Approach (the user picked it on 2026-12-03)

**Paper doll / cut-out puppet.** Generate each raven once as separate parts, and animate the parts in code. Rejected: per-frame sprite generation, which brings consistency drift and heavy cleanup. The hybrid of the two is deferred.

## Constraints

- **Local only:** ComfyUI at `~/ComfyUI` on the 7900 XTX (ROCm). It currently has SDXL base only and no custom nodes, and its clone is from 2026-11-15.
- **GPU only during generation, in a live session.** The runtime stays CPU-only; the art is just PNG files that `yggd` loads.
- **Licences:** prefer permissive model licences, so the art can ship if the user publishes the project. Concretely: SDXL (OpenRAIL-M), Pixel Art XL LoRA (OpenRAIL-M), Qwen-Image-Edit-2509 (Apache-2.0). Not Flux Kontext dev, which is non-commercial. My call: it closes no doors.
- **Runtime recolouring:** eyes and wing accents must stay recolourable to the live theme. They are separate masks, taken from reserved palette indices.

## Pipeline

The research behind this is in `docs/research/2026-12-03-comfyui-paper-doll.md`.

1. **Tooling:**
   - the official Comfy Org `comfy-local` Claude Code plugin (comfy-mcp, pinned at 0.11.x), with comfy-cli ≥ 1.14 and `uv`;
   - update the ComfyUI clone and add ComfyUI-Manager;
   - fallback: comfy-cli plus the ComfyUI HTTP API.
2. **Models and nodes:**
   - Pixel Art XL LoRA;
   - ComfyUI-RMBG (BiRefNet), to key out flat backgrounds instead of using LayerDiffuse;
   - controlnet_aux plus an SDXL lineart ControlNet;
   - Qwen-Image-Edit-2509 (fp8) to derive parts.
3. **Hero raven:** one canonical side-view raven on SDXL with the pixel LoRA, on a flat magenta background. A ControlNet silhouette drawn from the current puppet's proportions keeps the joints where the animation expects them. The user picks the master from a small contact sheet.
4. **Parts sheet:** the edit model turns the master into an exploded sheet: body, head, near wing, far wing, tail and legs, spaced apart, with extra overlap at each joint. A hand split of the master is the fallback.
5. **Cut-out:**
   - key out the background with BiRefNet and erode the alpha by 1 px against halos;
   - split the sheet into parts by connected components;
   - record a pivot per part in a `parts.json`.
6. **Reduce (a Python script in the repo, so it can be re-run):**
   - one shared scale factor for every part, with a nearest/box downscale;
   - threshold the alpha to 0 or 255;
   - quantise to a fixed palette of 8–16 colours;
   - write the eye and accent masks from reserved palette indices.
7. **Branch, three-slice:** window widths vary (950–1910 px), so the branch is three pieces in the same style:
   - a fixed **base** at the right edge (the thick, gnarled end and the fast taper);
   - a tileable thin **middle**, with the seam checked by tiling 3×;
   - a **tip** at the left edge.

   Each piece also exports a **centreline polyline** (in `parts.json`). The procedural veins, runes, shimmer, pulses and sweep follow that polyline, so the cyber layer hugs the organic shape instead of a straight bar.
8. **Runtime:** a `SpriteRaven` and a `SpriteBranch` implement the existing `SceneActor` trait. Each part is drawn with Cairo at its pivot, with the rotation and offset the procedural animation already computes. The masks are filled with the theme colours.
   - The procedural actors stay as the fallback if the art files are missing.
   - The summons peek and flyby use the same parts, at the summons scales (peek 3×; flyby growing 2.5× → 6× as it approaches, changed on 2026-12-03 because the user found 2× too easy to miss during a game and liked the perspective grow).
9. **Peck (the user's idea, 2026-12-03):** now and then, the peeking raven pecks at the screen: the head jabs toward the viewer (a quick scale-up plus a small forward offset of the head part), maybe with a tiny tap flash where the beak lands. Paper-doll parts make this a head-pivot animation, with no new art. Decide in the plan whether it plays in every peek, in some peeks, or only in repeats.

## Review points with the user

- Contact sheet of hero candidates: the user picks one.
- Parts layered in the live animation, in `yggd --demo`, before approval.
- Huginn vs Muninn: same body art with different accent colours (my call), or slightly different silhouettes (the user's call if they want it).

## Non-goals

Per-frame sprite animation; training a LoRA (only if consistency fails); Ratatoskr art.

## Risks

- **Joint gaps** when parts rotate: mitigated by overlap and draw order.
- **Detail lost at 48 px:** prompt for bold shapes, and allow hand touch-up.
- **Tooling churn:** comfy-mcp is pre-1.0, so pin it.
- **comfy-mcp may expect a comfy-cli workspace:** register `~/ComfyUI` with `comfy set-default`.

## Amendment (2026-12-03, the user, after seeing the heroes)

- **Not twins.** Each raven gets its own art, combined from the hero sheet:
  - **Huginn = A:** #6's purple-sheen head and subtle shading, with #4's cyan pattern on the wing and tail.
  - **Muninn = B:** #5's glowing tail feathers and throat streaks, with #3's black beak and head.
  - Both have **red eyes**; the user said they tie the pair together.
- **Glow colours.** At rest each raven shows the art's own colours: cyan patterns and red eyes.
  - When its function fires (Huginn: thinking and tools; Muninn: memory reads), the raven's theme colour floods its patterns and eyes with a **heavy phosphor glow** that overwhelms the base colours. The colour is Huginn red and Muninn green, taken from the live theme.
  - The base cyan is slightly dimmed so it does not fight the green or shift the red.
  - This replaces "eyes and wing accents are recoloured to the live theme at all times".
