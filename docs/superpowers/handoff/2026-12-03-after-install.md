# Handoff: after the first real install (2026-12-03)

The previous session ran in an agent terminal that predates the install, so it had no padding and no hooks loaded. Continue here in a fresh agent terminal opened from the bar button.

## State
- Branch `feat/mvp` (not merged to `main`). All 10 tasks are built and reviewed, as is the final fix wave: 140 tests pass and clippy is clean.
- The ledger with every ruling and every deferred minor is `.superpowers/sdd/2026-12-02-yggdrasil-pet/progress.md`, which is git-ignored. Read it first.
- What install did at 02:29:
  - binaries in `~/.local/bin` (`yggd`, `ygg-emit`, `ygg-ghostty`);
  - the user-level `~/.local/share/applications/com.mitchellh.ghostty.desktop` override;
  - `~/.config/yggdrasil-pet/{config.toml,pad}`;
  - the systemd user unit `yggd` (active);
  - 11 `ygg-emit --claude` hooks in `~/.claude/settings.json`.
- Unexplained: `~/.claude/settings.json.bak-yggdrasil` is dated 02:03, before the install. Its content is a correct pre-install copy (no ygg hooks, other keys identical), probably written by a subagent's test run. No other real-HOME files from that time were found.

## Hands-on checks owed (with the user, in this order)
1. **Padding:** this agent terminal has 96 px of top padding. If not, close ALL agent terminals and reopen (Ghostty single-instance).
2. **Live resize:** the band follows the window when it resizes or retiles. Risk: `set_default_size` on a mapped layer surface may not resize it. If so, use `set_size_request` on the DrawingArea, or remap.
3. **Easing:** do the `at` animation probe (does `hyprctl activewindow` report animated or final `at`?), then judge the easing feel (`ease_ms`, now 380 to match Hyprland's window animation; see check results below).
4. **Visibility:** focus changes, workspace switches, and hiding for non-agent windows and fullscreen.
5. **Click-through** inside the band.
6. **Real hook flow:** a prompt makes Huginn pace, a Read makes Muninn hop, Bash pulses the veins, and the end of the turn sweeps.
7. **Summons:** from another workspace, with the corner chosen by workspace side, repeats at 90 and 180 s then stopping, refocus cancelling it, and `waiting` playing only the peek. Measure the summons CPU.
8. **AskUserQuestion and ExitPlanMode:** do they raise PermissionRequest or Notification? If not, map PreToolUse for those tools to Attention.
9. **Lanes:** set the real bar-gap lanes in `~/.config/yggdrasil-pet/config.toml` using `yggd --debug` (stop the service first: `systemctl --user stop yggd`).

Not testable here: suspend, DPMS and hotplug. The user's screen never sleeps; remind them to enable it temporarily if the project is ever prepared for release.

## Next work after the checks
- **Fix findings** from the checks. Deferred minors are in the ledger; the triage marks which matter.
- **Finish the branch:** use superpowers:finishing-a-development-branch, merge to main, then delete the SDD workspace after collecting its rulings.
- **Raven art: APPROVED by the user on 2026-12-03.** The design is `docs/superpowers/specs/2026-12-03-raven-art-paper-doll-design.md`. Next step: write its implementation plan with superpowers:writing-plans, then build it subagent-driven (the user's default; at most 4 concurrent subagents, and watch temperatures). The ComfyUI generation needs the GPU, so do it in a live session with the user, who reviews the hero contact sheet and the parts animating live.
  - The Comfy Org `comfy-local` plugin is installed, with comfy-cli 1.29 as a uv tool. Its MCP loads in new sessions.
  - User feedback: the placeholders look like pigeons, so they need corvid features. The branch should be organic and gnarled, thick at the right.

## Check results (session of 2026-12-03, morning)
- 1 Padding: pass (`--window-padding-y=96,14` on the agent terminal).
- 2 Live resize: pass. `set_default_size` does resize the mapped layer surface (1910↔950 width tracked).
- 3 Easing: `hyprctl activewindow` reports the FINAL `at`. Interactive drags emit no socket2 events, so the perch stair-stepped at the 250 ms slow poll; fixed in 75513ec (burst extends while the target's geometry changes; ease is now quint over 380 ms to match Hyprland's easeOutQuint at speed 3.79). The user likes the smooth trail behind a shaken window ("seemed reasonable for the unexpected growth or shrinkage of a mystical branch").
- 4 Visibility: pass. The perch hides for non-agent windows (within ~10 ms) and for fullscreen.
- 5 Click-through: pass. Clicks in the band reach the terminal.
- 6 Hook flow: the user saw the colours flare at the right times.
- 7 Summons: plays from another workspace. The user loves it but found 2× too small to notice in a game, and liked a perspective "approach" grow, so the peek is now 3× and the flyby grows 2.5× → 6×. Summons CPU: ~4-6% of one core for the ~4 s it plays, then idle. Not yet seen: repeats at 90/180 s, refocus cancelling, `waiting` = peek only (unit-tested).
- 8 AskUserQuestion: DOES trigger a summons. No mapping change needed.
- 9 Lanes: done. Measured from the bar screenshot: gaps x=361-715 and 1116-1320 on DP-1, set in the live config and checked with `yggd --debug` (the red lane tint matches the gaps). `may_enter_bar` now requires the whole wingspan (HALF_SPAN 30 px) inside the lane, so the config holds true gap edges; revisit HALF_SPAN when the sprite art changes the raven's size.
- Next, per the user: finish and merge `feat/mvp` first, then the raven art plan (the spec now includes the peck idea).

## Raven art: Tasks 1-7 merged (2026-12-03, afternoon)
- The plan is `docs/superpowers/plans/2026-12-03-raven-art.md`. Tasks 1-7 were merged into `main` (6671681), pushed, and installed.
  - The service runs the new build with the procedural look, because there is no art yet.
  - CPU while the ravens move is ~2.1% of a core, down from ~2.6%: moving frames are timer-paced, no longer driven by the 165 Hz frame clock.
- The ledger is `.superpowers/sdd/2026-12-03-raven-art/progress.md`. It is git-ignored and has every ruling and deferred minor; keep it until Task 9 is done.
- **Next, live with the user (GPU, working hours):**
  0. A small builder task first: require `tip_w ≥ mid_w` in the Rust loader and in `ygg-art` validation. At exact multiples of the middle tile, drop one whole tile so a full tip shows. Without this, a short tip vanishes at about 60% of widths, because the layout keeps every join native and crops the tip from its left.
  1. Task 8: ComfyUI setup and workflows. Check disk space first; the Qwen-Image-Edit fp8 set is about 20 GB or more.
  2. Task 9: hero contact sheet (the user picks), parts sheet, cut and reduce, branch slices, pack, then live review in the running perch, including a repeat summons to see the peck.
- **Watch items at Task 9:**
  - whether breathing shimmers by a pixel row (nearest filter with fractional stretch);
  - flare (facing 0, sx 0.75) dropping sprite columns;
  - the cyber layer floating off a thin tip;
  - the eye-mask coverage (0.25);
  - the tap flash's ~49 ms visibility (`FLASH_THRESHOLD`).
- A permission classifier refused a subagent's `grim` + `ygg-emit` live check. Plan the live checks as controller and user steps.
