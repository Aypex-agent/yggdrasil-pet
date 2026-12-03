# Handoff: raven art generation (2026-12-03, evening)

Read this first, then the ledger `.superpowers/sdd/2026-12-03-raven-art/progress.md`, which is git-ignored and has every ruling. The spec, including the user's decisions, is in `docs/superpowers/specs/2026-12-03-raven-art-paper-doll-design.md`; read its **Amendment**.

## State
- Branch `feat/raven-art-gen`, not merged or pushed; tests are green. Commits since `main`:
  - tip-width rule (9a)
  - per-raven art with rest colours and phosphor glow (9b)
  - `ygg-art assemble` / `pack --no-branch` / `art_check` (9c)
  - palette derived from the art with no beak glow (9d)
  - the heroes, part cuts, workflows and the visual history
- **The user's picks:**
  - **Huginn** (raven A): hero #6's head and purple shading, #4's cyan pattern, red eye.
  - **Muninn** (raven B): #5's body and glow, #3's head with black beak and throat streaks, red eye.
  - Both use the art's colours at rest. When active, their theme colour floods the masks with a heavy phosphor halo.
  - **Branch = round 3, row 3** (seed 5203), saved as `tools/art/source/branch_pick.png`. It is the full 1536×640 render; nothing is clipped except the base running off the right edge, which is intended.
- **Ravens are done up to packing.**
  - Assemble with `uv run --project tools/art ygg-art assemble --parts tools/art/source/{huginn,muninn}_parts --scale 0.0625 --feet 512,900 --out tools/art/build/<bird>`. See `.superpowers/sdd/.../task-9c-report.md` and `task-9d-report.md` for the exact commands, and `art_check` for offscreen renders.
  - Both birds are 60×32 units, half_span 31, height 32.
  - The palette is in `tools/art/palette.json`, derived from the birds only.
- **ComfyUI** (`~/ComfyUI`, core 9e7bef5) is running on 127.0.0.1:8188 with `--disable-dynamic-vram --disable-pinned-memory`.
  - The user's `start.sh` does NOT pass those flags. To relaunch: `cd ~/ComfyUI && setsid sh -c 'echo $$ > comfyui.pid; exec ./venv/bin/python main.py --listen 127.0.0.1 --port 8188 --disable-dynamic-vram --disable-pinned-memory' > comfyui.log 2>&1 < /dev/null &`. Stop it with `./stop.sh`.
  - The Qwen edit workflows put the text encoder on the CPU (`CLIPLoader device=cpu`). Otherwise the 32 GB of RAM thrashes.
  - Run `POST /free` before switching between Qwen and SDXL.
  - The GPU peaks at a 92–97 °C junction during runs, against a 110 °C limit; keep batches at 6 or fewer.

## Next steps, in order
1. **Branch cut** from `branch_pick.png`:
   - key out the backdrop and its drop shadow (sample the backdrop colour; the shadow is a darker purple);
   - trim or keep the upward twigs so the base slice fits the 96 px band. The branch body sits in the bottom 48 px; the base and twigs may rise into the open half but not above it;
   - reduce at the scale that makes the mid-limb about 30–40 px thick;
   - pick the cuts so `tip_w ≥ mid_w` (9a rule) and the middle tile passes `ygg-art branch` (seam error ≤ 24, line ends within 2 px). The base is the twisted right end and the middle comes from the steady section.
   - Then re-run `ygg-art palette --from` with the bird parts AND the branch, so one shared palette covers both, and re-assemble the birds against it.
2. `ygg-art pack --huginn … --muninn … --branch … --out assets/art`, then render with `art_check`.
3. **Visual history** (the user asked for this): BEFORE installing, take fresh band shots of the current procedural look into `docs/visual-history/` (see its README and memory `visual-history-records`). Then install: `./install.sh` copies `assets/art`. Restart `yggd` and take the "after" shots with the art.
4. Live review with the user: idle, thinking (Huginn floods red), memory reads (Muninn floods green), and a summons with a repeat to see the peck.
   - Watch items: a pixel-row shimmer while breathing; flare (facing 0) dropping sprite columns; the cyber layer floating off a thin tip; the far wing being nearly one tone (9c concern); the peck flash lasting about 49 ms.
5. Then finish the branch with superpowers:finishing-a-development-branch. Push to the private repo only if the user asks.

## Open review items carried
Deferred minors are in the ledger. Two to re-check: the palette slot `c09` (rust brown) came from pushing a centre away from the eye colour; and with Lightning, the parts are not re-checked for the joint gaps that rotation can open.
