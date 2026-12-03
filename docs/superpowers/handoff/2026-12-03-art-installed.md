# Handoff: art installed; next = idle animations (2026-12-03)

Supersedes `2026-12-03-art-generation.md`. The ledger (`.superpowers/sdd/2026-12-03-raven-art/progress.md`, git-ignored) has every ruling.

## State
- Branch `feat/raven-art-gen`, not merged or pushed. Tests are green (pytest 62, cargo workspace, clippy).
- The paper-doll art is installed and live: `assets/art` → `~/.local/share/yggdrasil-pet/art`, and yggd logs "huginn loaded, muninn loaded, branch loaded".
- Branch art: the seed-5203 pick plus a generated straight-limb middle tile. The user picked seed 6006 ("definitely b"). The pipeline is in `tools/art/README.md`, under "The branch". It rebuilds byte-identical from the committed sources.
- Visual history 02 (before), 03 (after) and the full-width shot are committed.
- The user's verdict on seeing it live: "the branch looks great", and the runes and pulses lighting up on a prompt are "so sweeet!". Thinking (Huginn red) and memory reads (Muninn green) behave as intended. No shimmer or glitches.

## Owed
1. **Summons check (repeat, with the peck).** The user is running it with a short task in an agent terminal. Note that only bar-button agent terminals (`org.omarchy.agent`) show the band.
2. **Idle animations.** This is the user's request; see below. Use superpowers:brainstorming, then write a plan, then build.
3. Then finish the branch (superpowers:finishing-a-development-branch). Push only if the user asks.

## Idle animations: the user's request (verbatim gist)
> "they are a little... reserved in their animations. the small head movements are a nice touch, but they seem rather sedate when claude code is idle. could we build out some idle animations to break up the stillness every few minutes? a quick wing flare, or peck or two at the branch might go a long way to make the scene look more alive."

What exists today, in `crates/yggd/src/draw/raven.rs`:
- breathing: `BREATH_HZ` 0.25, `BREATH_AMP` 0.025;
- an idle "quirk" that is only a head tilt: `QUIRK_EVERY` 6–14 s, `QUIRK_SECS` 0.9;
- the peck pose (summons only; head +3,+1 ×1.15 about the neck pivot, `sprite_raven.rs`);
- `spread` for wings (used by Flare/Fly);
- `next_change()` / `pose_key()`, which let the renderer sleep while idle. New idle moves must feed `next_change` so the sleep keeps working (idle CPU budget: frame-paced at 30 fps idle).

Starting ideas for the brainstorm (the user named the first two):
- wing flare or rouse (a quick spread and shake);
- 1–3 pecks *down at the branch* (a new downward peck, not the summons' forward jab), maybe with a bark-chip speck;
- a short side-hop and settle;
- a preen (head to the shoulder);
- a glance at the other raven, or a turn to face it;
- a stretch (one wing extends).

Cadence: "every few minutes", staggered per raven so they never act in sync, Perch mode only (never while an agent is active).

## Cost note
The previous two sessions ran long: 809 and 277 calls, with context reaching 623k and 239k. Keep this one lean. Hand off around 150k, and do render/image checks in subagents (memory: `token-burn-long-sessions`).
