# Yggdrasil Pet: design

Date: 2026-12-02. Status: draft for the user's approval.

## Intent

A desktop pet overlay for the user's Omarchy (Hyprland 0.56) desktop, which runs their own "cybr" theme (a sharp, chamfered cyberpunk look; no rounded corners anywhere). The pet is Odin's ravens: Huginn (thought) and Muninn (memory). They perch on a cyber-Yggdrasil branch drawn at the top of the focused Ghostty terminal and act out what the AI agent in that terminal is doing.

Two jobs, in this order of loudness:

1. **Ambience (default):** subtle and alive at the edge of the eye while agents work. Never pulls attention.
2. **Summons (when an agent needs the user):** loud enough to notice from another workspace or app. A raven head peeks from a screen corner, then a second or two later a raven flies past, clipping that corner, over whatever the user is doing. It does not need to cross the whole screen.

It must be agent-agnostic. Claude Code comes first, but local agents (Hermes, Pi) and later local-model interfaces must be able to drive it through the same socket. Those local models are the reason it must stay off the GPU (see Constraints).

## Goals

- Click-through layer-shell overlay, 60 fps while animating, close to zero cost while idle or hidden.
- Follows the focused Ghostty window: position, size, workspace, fullscreen.
- Per-terminal agent state: the ravens show the state of the agent running in the focused terminal.
- A UNIX socket with a small, versioned JSON event schema that any agent can send to.
- Claude Code hooks plus a fast emitter that never blocks or slows the agent.
- Colours come from the active Omarchy theme, so with cybr they match the cybr palette exactly.
- A procedural placeholder renderer now, built so final pixel-art sprite sheets can replace it later without touching the state logic.

## Non-goals (v1)

- Ratatoskr (a squirrel messenger running down a vertical screen edge). The schema and the actor model leave room for it; nothing else is built.
- Final pixel art. Procedural placeholder shapes only.
- A Quickshell / GPU-rendered version. The user might want it later as a Claude Code-only v2, for when VRAM is plentiful.
- Agents inside tmux or over SSH (see Open edges).
- Sound.

## Anti-goals (it has failed if…)

- It ever takes focus or input, or blocks clicks.
- It covers terminal text.
- It uses the GPU or VRAM when it doesn't need to.
- An agent hook ever waits on it, errors because of it, or slows down when the daemon isn't running.
- It is loud when nothing needs the user.
- It looks rounded or soft, out of place next to the user's chamfered style.

## Constraints and facts found on this machine

- Hyprland 0.56.2. There is one monitor, DP-1, 1920×1080 at scale 1. The bar reserves the top 30px, and tiled windows start at y=35.
- Ghostty runs one process per window. Normal terminals have class `com.mitchellh.ghostty`. Agent terminals launched by `omarchy-agent` have class `org.omarchy.agent` (initialTitle `Ghostty`). **Both classes are targets.** For example, this design was written in a terminal running `ghostty(250068) → claude(250214)`, and Hyprland lists that window with pid 250068.
- Installed: `gtk4` 4.24, `gtk4-layer-shell` 1.3, `rust` 1.99.
- Theme colours: `~/.local/state/omarchy/current/theme/colors.toml`, the live copy of the active theme. The cybr source lives in `~/.config/omarchy/themes/cybr/`, and the repo `~/Work/omarchy-cybr` holds it; run `tools/sync-from-system.sh` there after changing theme files.
- Ghostty padding today is `window-padding-y = 14` in `~/.config/ghostty/config`.
- Layer surfaces seen through `hyprctl layers`:
  - `omarchy-bar` is on layer 2 (top), and `omarchy-dock` is on layer 2 at x 0–207.
  - `omarchy-notifications` is on layer 3 (overlay), covering x 1524–1920.
  - The perch sits on the `Top` layer, with the bar, so toasts on `Overlay` draw over the branch (amended 2026-12-03: on a shared layer the branch covered toasts). The summons stays on `Overlay`.
- Window border is 1 px and `gaps_out` is 4. Hyprland's `at`/`size` are global layout coordinates, and the bar's reserved 30 px is already counted in them (a tiled window reports `at.y = 35`).

## Approaches considered

| Approach | Trade-off | Verdict |
|---|---|---|
| **Rust**: gtk4-rs, gtk4-layer-shell, Cairo, CPU renderer | ~30 MB, steady frame times, slower edit-compile loop | **Chosen** |
| Python: PyGObject + Cairo | Fastest to iterate; 60–80 MB, garbage-collector pauses | Rejected: weaker on overhead |
| Quickshell (separate `qs` instance) | Hyprland and layer-shell built in, animation done on the GPU, more memory | Deferred to a possible Claude Code-only v2. The user wants to keep GPU and VRAM free for local models |

The perch placement was chosen from three options:

- **A (chosen):** pad the top of Ghostty and draw the branch inside that padding.
- **B (rejected):** a reserved strip, which pushes every window on the monitor down all the time.
- **C (rejected):** a perch over the bar, which leaves the ravens no room.

The user added that the gaps between bar sections are fair game for flight and for exits off the top of the screen.

## Design

### Process layout

A Cargo workspace at `~/Work/yggdrasil-pet` with two binaries.

- **`yggd`**, the daemon. A single GTK main loop. It owns the Hyprland tracker, the event socket, per-session state, the theme loader and the two overlay surfaces.
- **`ygg-emit`**, the emitter. It sends one datagram and exits, always with status 0, whatever happens.

The daemon sets `GSK_RENDERER=cairo` before GTK starts, so all drawing happens on the CPU and no GL or Vulkan context is created. Start it with a Hyprland `exec-once` or a systemd user service (builder's call).

### Event socket and schema

- Socket: `$XDG_RUNTIME_DIR/yggdrasil-pet.sock`. The user suggested `/tmp`, but the runtime dir is private to the user (my call).
- Type: **`SOCK_DGRAM`**. Sending is fire-and-forget. If the daemon is down, `sendto` fails immediately and the sender ignores it, so nothing ever blocks. Any language can send to it in two lines.
- Payload: one JSON object per datagram, schema v1:

```json
{
  "v": 1,
  "source": "claude-code",        // free text: "hermes", "pi", ...
  "session": "a1b2c3",            // the agent's own session id
  "event": "tool_exec",           // see table
  "pid": 250214,                  // optional: a pid inside the agent's terminal (usually the agent itself)
  "actor": null,                  // optional: force "huginn" | "muninn" | (future) "ratatoskr"
  "detail": "Bash"                // optional: tool name / short label, shown in debug mode only
}
```

Unknown fields are ignored and unknown events are logged and dropped, so the schema can grow without breaking older senders.

| event | Meaning | Ravens / branch (subtle unless noted) |
|---|---|---|
| `idle` | Session open, nothing running | Perched, slow breathing; occasional preen or head tilt; veins dim |
| `thinking` | Model is reasoning | Huginn paces and its accents glow in the theme accent; runes along the branch glow |
| `memory_read` | File reads, search, RAG, context compaction | Muninn hops, scans and may take a short flight up into the headroom; its accents glow in the theme green |
| `tool_exec` | Bash, MCP or other tool running | The branch's circuit-veins pulse in cyan; ravens watch the pulse |
| `complete` | Turn finished | A bright sweep runs along the branch, then the session decays to `idle` after ~3 s |
| `error` | Tool or turn failed | A yellow flicker on the veins; ravens ruffle. Not loud |
| `attention` | **The agent needs the user**: a permission prompt, or waiting for input | **Loud**: the summons cue (below). It also shows in the perch if that terminal is focused |
| `waiting` | Turn finished, and the agent has sat idle waiting for the next prompt | **Medium**: a single corner peek (no flyby, no repeats) if the user is elsewhere; it shows as `idle` in the perch |
| `session_end` | Agent exited | The session is forgotten |

### Binding sessions to windows

- When an event carries `pid`, the daemon walks parent processes up from it through `/proc/<pid>/stat` until it reaches a pid that belongs to a Hyprland client of a target class. That window address is cached for the session.
- With no `pid`, or no match, the session has no window. An unbound session never appears in a perch, but it can still trigger the summons.
- If several windows share a pid (Ghostty in single-instance mode), pick the most recently focused of them.
- The perch shows the state of the session bound to the focused window. If more than one session is bound to it, the one with the newest event wins. If no session is bound, the ravens idle.

### Hyprland tracking

- Connect to `$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/.socket2.sock`. React to `activewindowv2`, `openwindow`, `closewindow`, `movewindowv2`, `workspacev2`, `fullscreen`, `changefloatingmode` and the monitor events.
- Query state with direct requests to `.socket.sock` (`j/activewindow`, `j/clients`, `j/monitors`) instead of spawning `hyprctl`.
- socket2 sends no event when a window changes size because of layout or a drag. So for ~400 ms after any event, re-query at frame rate to follow the window's animation; at other times re-query at 4 Hz while a target is focused.
- **Builder: check** whether `at` reports the animated position or the final one. If it is the final one, ease the perch toward it so it doesn't jump ahead of the window.
- Hide the perch when:
  - the focused window is not a target;
  - it is fullscreen (`fullscreen != 0`);
  - it is on a special workspace.

### Perch geometry (approach A)

- Ghostty top padding becomes **96 px**: about 40 px of branch at the bottom and about 56 px of headroom above. The builder may tune these numbers.
- The change goes in `~/.config/ghostty/config` (`window-padding-y = 96,14`), and therefore applies to every Ghostty window. Unfocused terminals keep an empty band.
- Use the omarchy skill when editing this config, then `omarchy-restart-terminal`.
- **Perch surface geometry:**
  - The window's band runs from `at.y` to `at.y + pad` (pad = 96 by default). For a tiled window that is y 35 to 131:
    - headroom y 35–91;
    - branch y 91–131.
  - The surface is one layer-shell surface on the `Top` layer (so notification toasts draw over it), anchored top-left, with an empty input region and no keyboard interactivity.
  - Margins: left = `at.x` minus the monitor's x; top = 0.
  - Size: width = `size.x`, height = `at.y + pad` minus the monitor's y. It therefore starts at the top of the monitor and also covers the bar and the gap.
  - The drawing origin is shifted so that band y=0 is `at.y`.
  - Margins and size are updated whenever the window moves. In `--debug` mode the band outline is drawn, so any offset from the border or gap can be seen and corrected with a config offset (builder's call).
- **The bar area is a path rule, not a clip:** ordinary perch behaviour stays inside the band. A raven enters the bar area (y < `at.y`) only when flying up or out, and only through a **flight lane**.
- `pad` is a value in `config.toml` and must match Ghostty's `window-padding-y` top value. The daemon does not parse Ghostty's config. The debug outline shows any mismatch.
- **Install and uninstall (my call):**
  - `install.sh` sets the Ghostty padding and enables the daemon.
  - `uninstall.sh` restores `window-padding-y = 14` and disables the daemon.
  - If the daemon is simply stopped, the band stays empty; that's accepted.
- **Flight lanes:** a hand-tuned list of x-ranges where the bar has gaps, kept in `~/.config/yggdrasil-pet/config.toml`. The bar is a single full-width layer surface, so the gaps can't be read from `hyprctl layers`. Ship starting values: the builder takes a screenshot of the bar and picks the empty stretches. The ravens use them to fly up or leave the screen off the top edge. Running `yggd --debug` draws the lanes, the window bounds and the current session state, so the lanes can be tuned by eye.

### Summons (`attention`)

- **Fires when** an `attention` event arrives for a session whose window is not focused, or on a workspace that isn't visible, or for an unbound session.
- **What it does:**
  1. A temporary second layer-shell surface opens: full monitor, `Overlay` layer, click-through, on the monitor that has focus.
  2. A raven head (Huginn) peeks in from a corner for ~1.5 s.
  3. About 1–2 s later a raven flies past in an arc that clips that corner.
  4. The surface closes. It exists only while the cue plays, roughly 4 s in total.
- **Which corner (my call):** a **bottom** corner by default. The top-right is where notifications pop up (`omarchy-notifications`, x 1524–1920), and the top-left has the bar and dock.
  - Side: compare the agent's workspace id with the currently visible workspace. If it is higher, use the right side; if lower, the left.
  - The same workspace, or an unbound session, uses the bottom-right.
  - The flyby arc enters from that side, clips the corner and exits off the bottom or side edge.
- **Levels (user's choice, 2026-12-02):**
  - `attention` (blocked on the user) gets the full peek and flyby, with repeats.
  - `waiting` (turn finished, idle) gets one peek only, with no flyby and no repeats.
  - A `complete` while the user is away triggers nothing loud.
- **Builder: check** how this Claude Code version labels notification kinds (a `notification_type` field or matcher, or failing that the message text).
- **`attention` repeats** every 90 s, up to 3 times, until the session gets any new event or its window gains focus.
- **If the window is already focused:** no summons. The ravens in the perch turn toward the user and flare their wings, louder than normal but staying inside the perch.

### Rendering

- `GtkDrawingArea` with a Cairo draw function, driven by `add_tick_callback`.
- Frame rate: 60 fps while anything moves; idle breathing may drop to 30 fps. When the perch is hidden the tick callback is removed and nothing runs.
- **Who does what (my call):** each raven has its own state machine. The session's state picks the *lead* raven:
  - Huginn leads for `thinking` and `tool_exec`.
  - Muninn leads for `memory_read`.
  - Both share `complete` and `error`.

  The raven not leading stays in a "watch" variant of idle: it perches with its head turned toward the lead and its accents half-lit while the session is active. When the lead changes, the current animation finishes its beat (≤ 300 ms) before the next one starts, so the ravens never snap.
- **Actor model:**
  - Each raven is an `Actor` with `update(dt, &SceneState)` and `draw(&cairo::Context, &Palette)`.
  - Each actor has a small state machine (perch, pace, hop, flare, fly, peek, flyby) driven by the session state.
  - The branch is a separate `Branch` actor: veins, runes, sweep.
  - Ratatoskr slots in later as another actor with its own surface.
- **Placeholder art:** hard-edged polygons with chamfered corners and no curves on outlines, so they match the user's style. Ravens are a few polygons each, with eye and wing-accent shapes separate so they can glow.
- **Final art path:**
  - Aseprite sprite sheets: PNG plus the exported JSON with frame tags.
  - Loaded as Cairo image surfaces and drawn with nearest-neighbour filtering at integer scale.
  - A `SpriteActor` replaces each procedural actor, with the same interface.

### Palette

- Read `~/.local/state/omarchy/current/theme/colors.toml` at startup, and again when it changes (inotify), so a theme switch carries over live.
- If the file is missing or a key is absent, fall back to built-in cybr values.

| Role | colors.toml key | cybr value |
|---|---|---|
| Branch body / bark | `background` / `lighter_background` | `#05070D` / `#1F273F` |
| Veins idle / runes idle | `muted` (dimmed) | `#4A5C91` |
| Veins active (`tool_exec`) | `cyan` | `#00C5D5` |
| Raven body / feather edge | `dark_background` / `dark_foreground` | `#030408` / `#3A3C46` |
| Huginn idle eye → active | `selection` → `accent` | `#5F0214` → `#EA0026` |
| Muninn idle eye → active | green at 20% over the background → `green` | `#023613` → `#00FF41` |
| Error | `yellow` | `#FCD800` |
| Complete sweep | `bright_foreground` | `#C2C5CE` |

The user was shown an idle Huginn eye of `#31030E`. That colour is not in colors.toml, so the builder either computes it as red at 20% over the background or uses `selection` (`#5F0214`). Either is fine.

### Claude Code integration

- `ygg-emit --claude` reads the hook JSON from stdin and turns it into an event:
  - `session_id` → `session`
  - its parent pid → `pid`
  - `hook_event_name` and `tool_name` → `event`
- One command is used for every hook, configured in `~/.claude/settings.json` (use the update-config skill).

| Hook | Event |
|---|---|
| `UserPromptSubmit` | `thinking` |
| `PreToolUse`, tool ∈ {Read, Grep, Glob, NotebookRead, WebFetch, WebSearch} | `memory_read` |
| `PreToolUse`, any other tool | `tool_exec` |
| `PostToolUse` | `thinking` |
| `PostToolUseFailure` (if this version has it), or `PostToolUse` with an error | `error` |
| `PreCompact` | `memory_read` |
| `PermissionRequest` (this hook exists in the installed version) | `attention` |
| `Notification`: permission prompt, or a question to the user | `attention` |
| `Notification`: idle waiting for input | `waiting` |
| `Notification`: any other kind | ignored |
| `Stop` | `complete` |
| `StopFailure` | `error` |
| `SessionStart` / `SessionEnd` | `idle` / `session_end` |

- **Builder: check** these hook names against the installed Claude Code version before relying on them.
- The emitter must finish in under 5 ms, print nothing, and exit 0 on every path.
- A short `docs/protocol.md` will show Hermes and Pi senders: a Python snippet and `ygg-emit <event> --source X --session Y`.

### Testing without an agent

- `ygg-emit <event> [--session S] [--pid P]` sends any event by hand.
- `yggd --demo` cycles through all states.
- `yggd --debug` draws the overlay described above.
- Unit tests cover the parts that don't need a display:
  - schema parsing;
  - hook-to-event mapping;
  - the `/proc` pid walk (against a fake `/proc` tree);
  - session state decay;
  - summons repeat timing.

## Open edges (builder's or later)

- tmux, zellij or SSH break the parent-process walk, because the agent isn't a descendant of Ghostty. v1 shows these as unbound sessions: they trigger the summons only and never appear in a perch.
- Multi-monitor: in principle the code follows the focused window to any monitor. Only one monitor exists to test on.
- Whether unfocused Ghostty windows should show a dim, empty branch in their padding band. Not in v1.
- Packaging: a local git repo now. Push to a private `sittingonagate` repo only when the user asks.


## Amendment 2026-12-03 (user decisions after the first build)

- **Agent terminals only.** The perch targets only class `org.omarchy.agent`: the windows Omarchy's agent launcher opens, which the user's bar button uses for every Claude Code session. Plain Ghostty windows (`com.mitchellh.ghostty`) are left completely alone. The quake drop-down terminal is also out of scope; it is a separate, known-odd case the user will look at later.
- **Padding on agent windows only.**
  - The global Ghostty config is no longer edited.
  - Instead, `install.sh` adds a user-level desktop entry `~/.local/share/applications/com.mitchellh.ghostty.desktop`. It overrides the system one, which is how `xdg-terminal-exec` launches Ghostty, and its `Exec` points to a wrapper `~/.local/bin/ygg-ghostty`.
  - When the arguments include `--class=org.omarchy.agent`, the wrapper adds `--window-padding-y=<pad>,14` before `-e`. Otherwise it runs `/usr/bin/ghostty` unchanged.
  - `uninstall.sh` removes both files.
  - Risk: if Omarchy changes how agent terminals are launched, the padding silently disappears and the band would cover terminal text. `yggd --debug` shows this, and the README notes it.
- **Band split.** `pad` stays 96. The branch is the bottom half (48 px) and the open headroom is the top half. The split follows `pad`.
- **Branch art.** It is asymmetric and organic: a gnarled, ancient limb, thick at the right and tapering quickly, and it need not be uniform along its length. See `2026-12-03-raven-art-paper-doll-design.md`.
