# Yggdrasil Pet Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A click-through Wayland overlay in which two ravens perch on a cyber-Yggdrasil branch inside the top padding of the focused Ghostty window. They act out the agent's state, which any agent sends over a UNIX datagram socket, and they summon the user from any workspace when an agent is blocked.

**Architecture:** A Cargo workspace with three crates:
- `ygg-core`, a pure library with no GTK: protocol, hook mapping, session state machine, `/proc` walk, palette, config, Hyprland parsing, geometry.
- `ygg-emit`, a tiny fire-and-forget datagram sender.
- `yggd`, the GTK4 and gtk4-layer-shell daemon. It renders with Cairo on the CPU (`GSK_RENDERER=cairo`).

All decisions live in `ygg-core`, which is unit-tested. `yggd` is wiring plus drawing, and is verified by hand with `ygg-emit` and `--debug`/`--demo`.

**Tech Stack:** Rust 1.99 (edition 2024). Crates:
- `gtk4` 0.11
- `gtk4-layer-shell` 0.9 (against system lib 1.3)
- `cairo-rs` (the version `gtk4` re-exports, `gtk4::cairo`)
- `serde`/`serde_json`, `toml`, `tempfile` (dev only)

If `gtk4-layer-shell` 0.9 does not resolve against `gtk4` 0.11, use the newest pair that does and note it in the commit.

**Spec:** `docs/superpowers/specs/2026-12-02-yggdrasil-pet-design.md`. Read it before starting any task.

## Global Constraints

- The overlay never takes input. Every layer surface has an empty input region and `KeyboardMode::None`.
- No GPU use. `yggd` sets `GSK_RENDERER=cairo` before GTK initialises. No GL or Vulkan code anywhere.
- Socket: `$XDG_RUNTIME_DIR/yggdrasil-pet.sock`, `SOCK_DGRAM`. The env var `YGG_SOCKET` overrides it, for tests. Datagram size cap: 4096 bytes.
- Schema v1 fields: `v`, `source`, `session`, `event`, `pid?`, `actor?`, `detail?`. Unknown fields are ignored; unknown events are dropped.
- Events: `idle`, `thinking`, `memory_read`, `tool_exec`, `complete`, `error`, `attention`, `waiting`, `session_end`.
- Target window classes: `com.mitchellh.ghostty` and `org.omarchy.agent`.
- Defaults:
  - `pad` = 96 (band: headroom 56, branch 40)
  - complete→idle decay 3 s
  - `attention` repeat every 90 s, max 3 cues
  - lead-change settle ≤ 300 ms
  - post-event tracking burst 400 ms at frame rate, else 4 Hz while a target is focused
  - 60 fps active, 30 fps idle, 0 when hidden
- `ygg-emit` prints nothing, exits 0 on every path, and finishes in under 5 ms.
- Shapes are hard-edged and chamfered. No curves on outlines and no rounded corners.
- Commits end with the trailer lines from the session's attribution rule.

## Review Focus

1. **The daemon is down or the socket is stale** (the file exists but nobody is bound). The emitter still exits 0 at once and the agent never notices. Test: Task 3, `emit_with_stale_socket_exits_zero`.
2. **A garbage, oversized or wrong-version datagram.** The daemon drops it and keeps running. Test: Task 1, `parse_rejects_*`.
3. **Hyprland is restarted or socket2 drops.** The tracker reconnects using the signature from the environment, and a line split across two reads still parses. Test: Task 5, `line_buffer_handles_split_reads`. The reconnect loop is verified by hand in Task 8.
4. **The bound window closes, or its pid is reused by a new terminal.** The session loses its binding on `closewindow` and rebinds on its next event. Test: Task 4, `closewindow_unbinds_session`.
5. **Two agents in the same terminal** (one `claude` exits and another starts). The newest event wins and `session_end` clears the old one. Test: Task 4, `newest_session_wins_on_shared_window`.

---

## File map

```
yggdrasil-pet/
  Cargo.toml                      workspace
  crates/ygg-core/src/
    lib.rs                        re-exports
    protocol.rs                   Event, EventKind, Actor, parse_datagram
    claude.rs                     map_claude_hook(json, ppid) -> Option<Event>
    procwalk.rs                   find_client_pid(start, clients, proc_root)
    session.rs                    SessionStore, PerchView, Cue, lead raven, decay, summons scheduling
    palette.rs                    Palette::from_colors_toml / fallback_cybr
    config.rs                     Config (pad, lanes, offsets, timings) from toml
    hypr.rs                       socket2 line parsing, Client/Monitor JSON, LineBuffer
    geometry.rs                   perch_rect, band_origin, summons_corner, visibility
  crates/ygg-emit/src/main.rs
  crates/yggd/src/
    main.rs                       args (--debug, --demo), env, GTK app
    ipc.rs                        datagram socket → glib main loop
    tracker.rs                    Hyprland socket2 thread + request socket, polling
    perch.rs                      perch layer surface + tick loop
    summons.rs                    temporary full-monitor surface
    draw/mod.rs                   Scene, Actor trait
    draw/branch.rs  draw/raven.rs draw/shapes.rs (chamfered polygon helpers)
    theme.rs                      load + GFileMonitor on colors.toml
  config/config.example.toml
  install.sh  uninstall.sh  systemd/yggd.service
  docs/protocol.md
```

---

### Task 1: Workspace and protocol

**Files:**
- Create: `Cargo.toml`, `crates/ygg-core/Cargo.toml`, `crates/ygg-core/src/{lib.rs,protocol.rs}`, `.gitignore` (`target/`)
- Test: `crates/ygg-core/src/protocol.rs` (`#[cfg(test)]`)

**Interfaces — Produces:**
- `enum EventKind { Idle, Thinking, MemoryRead, ToolExec, Complete, Error, Attention, Waiting, SessionEnd }` (serde `snake_case`)
- `enum Actor { Huginn, Muninn, Ratatoskr }`
- `struct Event { v: u32, source: String, session: String, event: EventKind, pid: Option<u32>, actor: Option<Actor>, detail: Option<String> }` (Serialize + Deserialize)
- `fn parse_datagram(bytes: &[u8]) -> Result<Event, ParseError>`
- `const MAX_DATAGRAM: usize = 4096`

- [ ] **Step 1: Write failing tests**
  - `parse_accepts_minimal`: `{"v":1,"source":"pi","session":"s","event":"thinking"}` gives `EventKind::Thinking` and `pid == None`.
  - `parse_ignores_unknown_fields`: an extra `"foo":1` still parses.
  - `parse_rejects_unknown_event`: `"event":"dance"` gives `Err`.
  - `parse_rejects_wrong_version`: `"v":2` gives `Err`.
  - `parse_rejects_oversize`: 4097 bytes gives `Err`.
  - `parse_rejects_garbage`: `b"\xff\x00"` gives `Err`.
- [ ] **Step 2:** Run `cargo test -p ygg-core protocol`. Expect them to FAIL to compile.
- [ ] **Step 3:** Implement the types and `parse_datagram`. Check size first, then `serde_json::from_slice`, then reject `v != 1`.
- [ ] **Step 4:** Run `cargo test -p ygg-core protocol`. Expect all PASS.
- [ ] **Step 5:** Commit `feat(core): event protocol v1`.

### Task 2: Claude Code hook mapping

**Files:** Create `crates/ygg-core/src/claude.rs` (tests inline)

**Interfaces:**
- Consumes: `Event`, `EventKind`.
- Produces: `fn map_claude_hook(hook: &serde_json::Value, agent_pid: u32) -> Option<Event>`, with `source = "claude-code"`, `session = hook.session_id`, `pid = Some(agent_pid)`, and `detail = tool_name`.

Mapping (the spec's table plus user choice B):

| `hook_event_name` | Condition | Result |
|---|---|---|
| `UserPromptSubmit` | | `Thinking` |
| `PreToolUse` | `tool_name` ∈ {Read, Grep, Glob, NotebookRead, WebFetch, WebSearch} | `MemoryRead` |
| `PreToolUse` | any other tool | `ToolExec` |
| `PostToolUse` | | `Thinking` |
| `PostToolUseFailure`, `StopFailure` | | `Error` |
| `PreCompact` | | `MemoryRead` |
| `PermissionRequest` | | `Attention` |
| `Notification` | `notification_type` ∈ {`permission_prompt`, `elicitation_dialog`} | `Attention` |
| `Notification` | `notification_type == "idle_prompt"` | `Waiting` |
| `Notification` | no `notification_type` | `Attention` if the message contains "permission" or "needs your", `Waiting` if it contains "waiting for your input", else `None` |
| `Notification` | any other type | `None` |
| `Stop` | | `Complete` |
| `SessionStart` | | `Idle` |
| `SessionEnd` | | `SessionEnd` |
| anything else | | `None` |

- [ ] **Step 0: Check the installed version (2.1.334) against this table.** Use the claude-code-guide agent, or the docs, to confirm the `Notification` payload's `notification_type` values and that the hooks `PermissionRequest`, `PostToolUseFailure` and `StopFailure` exist. Adjust the table and the tests to whatever is true, and note any change in the commit message.
- [ ] **Step 1: Write failing tests.** One test per row above, named `maps_<hook>_<case>`. Each builds the JSON with `serde_json::json!` and asserts the `EventKind`. Also `maps_unknown_hook_to_none`.
- [ ] **Step 2:** Run `cargo test -p ygg-core claude`. Expect FAIL.
- [ ] **Step 3:** Implement `map_claude_hook`.
- [ ] **Step 4:** Run `cargo test -p ygg-core claude`. Expect PASS.
- [ ] **Step 5:** Commit `feat(core): map Claude Code hooks to events`.

### Task 3: `ygg-emit`

**Files:** Create `crates/ygg-emit/{Cargo.toml,src/main.rs}` and `crates/ygg-emit/tests/emit.rs`

**Interfaces:**
- Consumes: `Event`, `map_claude_hook`.
- Produces the CLI:
  - `ygg-emit --claude`: reads hook JSON on stdin; `agent_pid` = the emitter's parent pid (`std::os::unix::process::parent_id()`).
  - `ygg-emit <event> [--source S] [--session S] [--pid P] [--actor A] [--detail D]`: defaults are source `"manual"`, session `"manual"`, pid = parent pid.
  - Socket path from `YGG_SOCKET`, else `$XDG_RUNTIME_DIR/yggdrasil-pet.sock`.
- Hand-roll the argument parsing so the binary stays small and fast; no clap.
- Every error path is swallowed, and the process exits 0.

- [ ] **Step 1: Write failing integration tests.** Each binds a `UnixDatagram` at a tempdir path and runs the binary with `YGG_SOCKET` set:
  - `emit_manual_event_arrives`: `ygg-emit thinking --session t1` delivers a datagram that parses to `Thinking` with session `t1`.
  - `emit_claude_stdin_arrives`: piping the `PreToolUse`/`Bash` JSON delivers `ToolExec`.
  - `emit_with_no_socket_exits_zero`: the path doesn't exist. Exit status 0, stdout and stderr empty.
  - `emit_with_stale_socket_exits_zero`: bind, then drop the socket (the file stays). Exit 0 in under 50 ms of wall time.
  - `emit_garbage_stdin_exits_zero`: `--claude` with stdin `not json`. Exit 0 and nothing sent.
- [ ] **Step 2:** Run `cargo test -p ygg-emit`. Expect FAIL.
- [ ] **Step 3:** Implement. Build the `Event`, `serde_json::to_vec`, `UnixDatagram::unbound()?.send_to(...)`, and ignore all errors.
- [ ] **Step 4:** Run `cargo test -p ygg-emit`. Expect PASS. Then run `cargo build --release -p ygg-emit && hyperfine -N 'target/release/ygg-emit idle'`. If hyperfine is missing, use a 100× loop under `time`. Expect a mean under 5 ms.
- [ ] **Step 5:** Commit `feat(emit): fire-and-forget event sender`.

### Task 4: Session store, process walk and summons scheduling

**Files:** Create `crates/ygg-core/src/{procwalk.rs,session.rs}` (tests inline; the fake proc tree is built in a tempdir)

**Interfaces:**
- Consumes: `Event`, `EventKind`, `Actor`.
- Produces:
  - `fn find_client_pid(start: u32, client_pids: &HashSet<u32>, proc_root: &Path) -> Option<u32>`. Reads field 4 (ppid) of `<root>/<pid>/stat`; the comm field may contain spaces or `)`, so parse after the last `)`. Stops at pid 1 and caps at 64 hops.
  - `struct WindowRef { address: String, pid: u32, workspace: i64, focus_history_id: i64 }`.
  - `struct SessionStore`, with `now` passed in as `Instant` on every call:
    - `fn apply(&mut self, ev: Event, windows: &[WindowRef], proc_root: &Path, now: Instant)`. It binds pid → window address. If several windows share the matched pid, it picks the lowest `focus_history_id`.
    - `fn window_closed(&mut self, address: &str)`
    - `fn perch_view(&self, focused_address: Option<&str>, now: Instant) -> PerchView`
    - `fn due_cues(&mut self, focused_address: Option<&str>, visible_workspace: i64, now: Instant) -> Vec<Cue>`
  - `struct PerchView { state: EventKind, lead: Option<Actor>, since: Instant }`:
    - `state` is `Idle` when nothing is bound.
    - Lead: Huginn for `Thinking`/`ToolExec`, Muninn for `MemoryRead`, `None` (both) for the rest.
    - An `actor` field on the event overrides the lead.
    - `Waiting` shows as `Idle`.
    - `Complete` turns into `Idle` after 3 s.
  - `struct Cue { kind: CueKind, session: String, workspace: Option<i64> }` and `enum CueKind { Summons, Peek }`.

- [ ] **Step 1: Write failing tests**
  - `walk_finds_ancestor_client`: fake chain 300→200→100, clients {100}. Returns `Some(100)`.
  - `walk_handles_paren_in_comm`: comm `(a) b)` still parses.
  - `walk_stops_without_match`: returns `None`.
  - `walk_survives_missing_proc`: start pid has no dir. Returns `None`.
  - `binds_session_to_window_via_pid`
  - `unbound_session_never_in_perch`
  - `newest_session_wins_on_shared_window`
  - `session_end_removes_session`
  - `closewindow_unbinds_session`
  - `complete_decays_to_idle_after_3s`: check at 2.9 s and at 3.1 s.
  - `lead_is_huginn_for_thinking_muninn_for_memory`
  - `actor_field_overrides_lead`
  - `attention_unfocused_yields_summons_then_repeats_at_90s_max_3`: cues at t=0, 90 and 180, none at 270.
  - `attention_cancelled_by_new_event`
  - `attention_cancelled_when_window_focused`
  - `attention_on_focused_window_yields_no_cue`
  - `waiting_unfocused_yields_single_peek_no_repeat`
  - `complete_unfocused_yields_no_cue`
  - `unbound_attention_yields_summons`
- [ ] **Step 2:** Run `cargo test -p ygg-core session procwalk`. Expect FAIL.
- [ ] **Step 3:** Implement. Keep the per-session record: kind, last event time, bound address, cue count, next cue time.
- [ ] **Step 4:** Run the same tests. Expect PASS.
- [ ] **Step 5:** Commit `feat(core): session state, window binding, summons scheduling`.

### Task 5: Hyprland parsing, geometry, palette, config

**Files:** Create `crates/ygg-core/src/{hypr.rs,geometry.rs,palette.rs,config.rs}` and `config/config.example.toml`

**Interfaces — Produces:**
- `hypr.rs`:
  - `struct Client { address, class, pid: u32, at: (i32,i32), size: (i32,i32), workspace: Workspace { id: i64, name: String }, fullscreen: i32, monitor: i64, focus_history_id: i64 }`, deserialized from `j/clients` and `j/activewindow`. `activewindow` returns `{}` when nothing is focused, giving `None`.
  - `struct Monitor { id, name, x, y, width, height, scale: f64, active_workspace: Workspace, focused: bool }`
  - `enum HyprEvent { ActiveWindow(Option<String>), OpenWindow(String), CloseWindow(String), MoveWindow(String), Workspace(i64), Fullscreen(bool), ChangeFloating(String), Monitor, Other }`
  - `fn parse_event_line(line: &str) -> HyprEvent`. The format is `name>>data`.
  - `struct LineBuffer`, with `fn push(&mut self, bytes: &[u8]) -> Vec<String>`
  - `const TARGET_CLASSES: [&str; 2]`
  - `fn is_target(c: &Client) -> bool`
- `geometry.rs`:
  - `struct Rect { x: i32, y: i32, w: i32, h: i32 }`
  - `fn perch_rect(c: &Client, m: &Monitor, pad: i32, offset_y: i32) -> Rect`. Gives the surface margins and size relative to the monitor: `x = at.x - m.x`, `y = 0`, `w = size.x`, `h = at.y + pad + offset_y - m.y`.
  - `fn band_origin(c: &Client, m: &Monitor, offset_y: i32) -> i32`, the y of band top inside the surface: `at.y + offset_y - m.y`.
  - `fn perch_visible(c: Option<&Client>) -> bool`. False if there is no client, it is not a target, `fullscreen != 0`, or the workspace name starts with `special:`.
  - `enum Corner { BottomLeft, BottomRight }`
  - `fn summons_corner(agent_ws: Option<i64>, visible_ws: i64) -> Corner`
- `palette.rs`:
  - `struct Rgb(f64,f64,f64)`
  - `struct Palette { branch_body, bark, vein_idle, vein_active, raven_body, feather_edge, huginn_idle, huginn_active, muninn_idle, muninn_active, error, sweep: Rgb }`
  - `fn Palette::fallback_cybr() -> Palette`
  - `fn Palette::from_colors_toml(s: &str) -> Palette`
  - `fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb`
- `config.rs`:
  - `struct Config { pad: i32, offset_y: i32, lanes: Vec<(i32,i32)>, fps_active: u32, fps_idle: u32 }`, with `Default` set to the Global Constraints values. `lanes` is empty by default.
  - `fn Config::from_toml(s: &str) -> Config`: missing keys fall back to the defaults, and a parse error gives `Default`.

Palette keys follow the spec's Palette table:
- `muninn_idle = mix(background, green, 0.2)`
- `huginn_idle = selection`
- missing keys take their `fallback_cybr()` value

- [ ] **Step 1: Write failing tests**
  - `perch_rect_tiled_window`: client at (965,35) size (950,1040), monitor at 0,0, pad 96, offset 0. Gives `Rect{x:965,y:0,w:950,h:131}`, and `band_origin == 35`.
  - `perch_rect_second_monitor`: monitor x=1920, client at.x=2000. Gives x=80.
  - `perch_hidden_fullscreen`, `perch_hidden_special_workspace`, `perch_hidden_non_target`, `perch_shown_for_both_target_classes`
  - `corner_right_when_agent_ws_higher`, `corner_left_when_lower`, `corner_bottom_right_when_same_or_unbound`
  - `parse_activewindowv2_line` (`activewindowv2>>55c5a65eb330`), `parse_empty_activewindow` (`activewindowv2>>` gives `ActiveWindow(None)`), `parse_unknown_line_is_other`
  - `line_buffer_handles_split_reads`: push `b"openwin"` then `b"dow>>a,1,c,t\nfoc"`. Gives exactly one line, and keeps `foc` buffered.
  - `client_json_parses_real_sample`: use the `hyprctl activewindow -j` object recorded in the spec's constraints (class `org.omarchy.agent`, at [965,35]). Save it as `crates/ygg-core/tests/data/activewindow.json`.
  - `activewindow_empty_object_is_none`
  - `palette_from_cybr_colors_toml`: read the real file's contents, copied into `tests/data/colors.toml`. Expect `huginn_active == #EA0026`, `muninn_active == #00FF41`, `vein_active == #00C5D5`, `error == #FCD800`, `sweep == #C2C5CE`.
  - `palette_partial_file_falls_back`: only `accent = "#123456"` gives `huginn_active` #123456 and every other role the fallback.
  - `palette_garbage_falls_back`
  - `config_defaults`, `config_partial_overrides_pad`, `config_garbage_is_default`
- [ ] **Step 2:** Run `cargo test -p ygg-core`. Expect the new tests to FAIL.
- [ ] **Step 3:** Implement the four modules. Write `config/config.example.toml` listing every key with its default, and `lanes = []` with a comment saying how to tune the lanes with `yggd --debug`.
- [ ] **Step 4:** Run `cargo test -p ygg-core`. Expect all PASS.
- [ ] **Step 5:** Commit `feat(core): hyprland parsing, geometry, palette, config`.

### Task 6: `yggd` skeleton: socket, tracker, perch surface, debug overlay

**Files:** Create `crates/yggd/{Cargo.toml,src/main.rs,src/ipc.rs,src/tracker.rs,src/perch.rs,src/theme.rs}`

**Interfaces:**
- Consumes: everything in `ygg-core`.
- Produces:
  - `struct App` (in `main.rs`), owning `SessionStore`, `Config`, `Palette`, `TrackerState { clients: Vec<Client>, active: Option<Client>, monitors: Vec<Monitor> }`, and the `Perch`.
  - `fn Perch::new(app: &gtk::Application) -> Perch`
  - `fn Perch::update(&self, rect: Option<Rect>, band_y: i32)`
  - `fn Perch::set_view(&self, view: PerchView, palette: &Palette)`
  - `fn ipc::listen(path: &Path, tx: async_channel::Sender<Event>)` (or `glib::unix_fd_add_local` on a non-blocking `UnixDatagram`). It removes a stale socket file before binding and drops datagrams that fail to parse.
  - `fn tracker::spawn(tx) -> ()`. A thread reads socket2 through a `LineBuffer` and reconnects with 1 s backoff on EOF or error. Requests go to `.socket.sock` by writing `j/activewindow`, `j/clients` or `j/monitors` and reading to EOF. It sends `TrackerUpdate` to the main loop.
  - Polling: after any event, re-query `activewindow` every frame for 400 ms; otherwise every 250 ms while a target is focused.

Notes:
- **Perch surface setup:**
  - `gtk4_layer_shell`: `init_layer_shell`, `Layer::Overlay`, anchor Top+Left, `KeyboardMode::None`, exclusive zone -1.
  - Namespace `yggdrasil-perch`.
  - Empty input region: in `connect_realize`, `surface.set_input_region(&cairo::Region::create())`.
  - Hide by `set_visible(false)`. Set margins and default size from `Rect`.
- **Theme:** `theme.rs` loads `~/.local/state/omarchy/current/theme/colors.toml`, with `Palette::from_colors_toml`, and watches it with `gio::File::monitor_file`. Reload on change, and also watch the `current/theme` symlink's parent, because `omarchy theme set` replaces the directory.
- **`--debug` draws:**
  - the band outline (1 px in `vein_active`);
  - the branch line at band top + 56;
  - the flight lanes, as translucent columns over y < band top;
  - the current `PerchView` state as text.

  This task draws no ravens; a plain filled rectangle stands in for the branch.
- **Startup order:** set `GSK_RENDERER=cairo` with `std::env::set_var` (inside `unsafe` in edition 2024) before `gtk::init`/`Application::new`.
- **Config path:** `~/.config/yggdrasil-pet/config.toml`, or the defaults if it is missing.

- [ ] **Step 1: Check what `at` reports while a window animates.** Run `hyprctl dispatch movewindow l` on a Ghostty window, then poll `hyprctl activewindow -j` every 20 ms (Monitor tool or a short loop). Record whether `at` passes through in-between values. If it only reports the final value, add easing in `Perch::update`: 150 ms ease-out toward the new rect. Note the finding in the commit.
- [ ] **Step 2:** Implement the files above. Run `cargo build -p yggd`. Expect it to build with no warnings from our crates.
- [ ] **Step 3: Check by hand on the desktop.** Run `cargo run -p yggd -- --debug`. Focus a Ghostty window, then:
  - The band outline hugs the top of the window, and the surface follows tiling, focus changes and workspace switches.
  - The surface hides when Chrome is focused, and when Ghostty is fullscreen (`hyprctl dispatch fullscreen`).
  - Clicking inside the band reaches the terminal; it is click-through.
  - `GSK_RENDERER` is in effect: `cat /proc/$(pgrep yggd)/environ | tr '\0' '\n' | grep GSK` shows `cairo`, and no `renderD128` file descriptor appears under `ls -l /proc/$(pgrep yggd)/fd`.
  - `ygg-emit thinking` sent from inside that Ghostty changes the debug state text to `Thinking`, and `ygg-emit` sent from another Ghostty doesn't change it.
  - Reconnect: you can't restart Hyprland safely in a live session. Instead, start `yggd` with `HYPRLAND_INSTANCE_SIGNATURE` set to a bogus value, and check that it logs a reconnect attempt every second without crashing or spinning the CPU. Then rely on the same code path for a real drop.

  Take a screenshot with `grim` and save it under `docs/screens/task6-debug.png`.
- [ ] **Step 4:** Commit `feat(yggd): layer-shell perch surface, tracker, socket, debug overlay`.

### Task 7: Procedural actors and animation

**Files:** Create `crates/yggd/src/draw/{mod.rs,shapes.rs,branch.rs,raven.rs}`; modify `perch.rs` to drive them.

**Interfaces — Produces:**
- `trait Actor { fn update(&mut self, dt: f64, scene: &SceneState); fn draw(&self, cr: &cairo::Context, pal: &Palette); fn is_animating(&self) -> bool; }`
- `struct SceneState { view: PerchView, band: Rect, lanes: Vec<(i32,i32)>, t: f64, focused_on_attention: bool }`
- `fn shapes::chamfer_poly(cr, pts: &[(f64,f64)])`, which moves to the points and joins them with lines only
- `fn shapes::chamfer_rect(cr, x, y, w, h, cut)`
- `struct Branch`, and `struct Raven { who: Actor, x: f64, y: f64, facing: i8, mode: RavenMode }`
- `enum RavenMode { Perch, Watch, Pace, Hop, Flare, Fly, Peek, Flyby }`
- `fn Raven::draw_at(&self, cr, pal, scale)`, reused by the summons in Task 8

Behaviour (from the spec's event table):
- **Idle:** both perch and breathe (2–3 % vertical scale at 0.25 Hz). Every 6–14 s (random) one raven preens or tilts its head. Veins at `vein_idle`, eyes at `*_idle`.
- **Thinking:** Huginn paces left and right along the branch and its eyes and wing accents go `huginn_active`. Runes glow (small chamfered glyphs along the branch). Muninn is in `Watch`: it faces Huginn, at half accent (`mix(idle, active, 0.5)`).
- **MemoryRead:** Muninn hops, and every 3–6 s it makes a short flight up into the headroom and back. Its accents go `muninn_active`. Huginn watches.
- **ToolExec:** vein pulses (`vein_active`) travel along the branch; both ravens face the pulse.
- **Complete:** a `sweep` band travels left to right across the branch over 0.8 s.
- **Error:** veins flicker in `error` 3× over 0.6 s and both ravens ruffle (a quick scale jitter).
- **Attention, while focused:** both turn toward the viewer and `Flare`, held while the state lasts.
- **Lead change:** the current mode finishes its beat (≤ 300 ms) before it switches.
- **Flight:** a raven may enter y < band top only while `Fly`, and only if its x lies inside a lane. With no lanes, it flies only within the headroom.
- **Tick loop:** `add_tick_callback` runs while any actor `is_animating()` or the state is not `Idle`. In `Idle` it throttles to `fps_idle` by skipping frames. It is removed when the perch hides.
- **`--demo`:** cycles every state for 4 s each, using a fake session bound to the focused window.

- [ ] **Step 1: Write failing tests** in `draw/raven.rs`, for the pure mode logic only:
  - `raven_mode_for_state`: the lead and watch modes for each `EventKind`.
  - `flight_blocked_outside_lanes`: `Raven::may_enter_bar(x, lanes)` is false outside every lane and true inside one.
  - `lead_switch_waits_for_beat`: a switch requested mid-beat only takes effect after ≤ 0.3 s.
- [ ] **Step 2:** Run `cargo test -p yggd draw`. Expect FAIL.
- [ ] **Step 3:** Implement the actors, wire them into `perch.rs`, and keep `--debug` drawing on top.
- [ ] **Step 4:** Run `cargo test -p yggd`. Expect PASS.
- [ ] **Step 5: Check by hand.** Run `cargo run -p yggd -- --demo` and watch every state, then:
  - Run `top -p $(pgrep yggd)` for 30 s in `Idle`, then 30 s in `Thinking`. Record the average CPU %. The target is under 3 % of one core while active, and RSS under 60 MB.
  - Take one `grim` screenshot per state into `docs/screens/task7-<state>.png`.
- [ ] **Step 6:** Commit `feat(yggd): procedural ravens and branch`.

### Task 8: Summons overlay

**Files:** Create `crates/yggd/src/summons.rs`; modify `main.rs` to poll `SessionStore::due_cues` once per second, and on every tracker update.

**Interfaces:**
- Consumes: `Cue`, `CueKind`, `summons_corner`, `Raven::draw_at`, `Palette`.
- Produces: `fn summons::play(app: &gtk::Application, monitor: &Monitor, corner: Corner, kind: CueKind, palette: &Palette)`. It creates a layer surface:
  - `Overlay` layer, anchored on all four edges, namespace `yggdrasil-summons`;
  - empty input region, `KeyboardMode::None`, exclusive zone -1;
  - shown on the focused monitor (`gtk4_layer_shell::set_monitor` with the matching `gdk::Monitor`).
  - It is destroyed when the animation ends.
  - If one is already playing, new cues are dropped (they are not queued).

Timeline:
- **`Peek`:** a raven head slides in from the corner edge 0–0.3 s, holds and tilts to 1.5 s, then slides out by 1.8 s. Total about 1.8 s.
- **`Summons`:** the peek, then a pause to 2.8 s, then a flyby from 2.8 to 4.0 s. The flyby is a polyline arc that enters from the corner's side edge, cuts across the corner region (it stays within 360 px of both edges) and exits off the bottom edge. Huginn uses full `huginn_active` accents and is drawn at 2× the perch scale.

- [ ] **Step 1: Write a failing test** `flyby_path_stays_in_corner_region`. Sample the flyby path function at 50 points, for both corners on a 1920×1080 monitor. Every point inside the screen lies within 360 px of the corner's two edges.
- [ ] **Step 2:** Run `cargo test -p yggd summons`. Expect FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `cargo test -p yggd`. Expect PASS.
- [ ] **Step 5: Check by hand.**
  - Start `yggd`. In Ghostty on workspace 4, run `sleep 5; ygg-emit attention --session s1`, then switch to the Chrome window on workspace 2. A raven peeks from the bottom-right and flies past about 1 s later, and clicks still reach Chrome. It repeats at about 90 s and 180 s, then stops.
  - Repeat, but switch back to the Ghostty after the first cue. There are no further cues.
  - Run `ygg-emit waiting --session s2` from another workspace. You see one peek and no flyby.
  - Record the first summons with `wf-recorder` (or `grim` frames) into `docs/screens/task8-summons.mp4`.
- [ ] **Step 6:** Commit `feat(yggd): summons overlay`.

### Task 9: Install, Claude Code hooks, protocol doc

**Files:** Create `install.sh`, `uninstall.sh`, `systemd/yggd.service`, `docs/protocol.md` and `README.md`. Modify, through the scripts: `~/.config/ghostty/config` and `~/.claude/settings.json`.

**Interfaces:**
- Consumes: the `ygg-emit` CLI (Task 3) and `config/config.example.toml` (Task 5).
- Produces: the installed user setup.

`install.sh` (idempotent):
1. `cargo build --release`, then install `yggd` and `ygg-emit` into `~/.local/bin`.
2. Copy `config.example.toml` to `~/.config/yggdrasil-pet/config.toml`, only if it is absent.
3. Change `window-padding-y = 14` to `window-padding-y = 96,14` in `~/.config/ghostty/config`. Back the file up first to `config.bak-yggdrasil`. Then run `omarchy-restart-terminal`, but only after asking: the script prints a prompt, because it closes the user's terminals.
4. Install `systemd/yggd.service` (a user unit with `PartOf=graphical-session.target`, `After=graphical-session.target`, `Restart=on-failure`) into `~/.config/systemd/user/`, then `systemctl --user enable --now yggd`.
5. Merge hooks into `~/.claude/settings.json` with `jq`, after backing it up to `settings.json.bak-yggdrasil`. Add one entry per event, each with command `~/.local/bin/ygg-emit --claude` and `"timeout": 5`. The events are `SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `PostToolUseFailure`, `PermissionRequest`, `Notification`, `PreCompact`, `Stop`, `StopFailure` and `SessionEnd`. Leave the existing `herdr-agent-state.sh` SessionStart hook untouched. Skip any event that already has a `ygg-emit` hook.

`uninstall.sh` reverses each step:
- removes only hooks whose command contains `ygg-emit`;
- restores `window-padding-y = 14`;
- disables and removes the unit;
- removes the binaries;
- leaves the config directory.

`docs/protocol.md` covers:
- the schema table;
- the socket path;
- a 6-line Python sender (`socket.socket(AF_UNIX, SOCK_DGRAM).sendto(json.dumps(ev).encode(), path)`, in a try/except that ignores errors);
- the `ygg-emit` CLI;
- guidance for Hermes and Pi: send `pid` = the agent process's own pid so the event binds to its terminal.

- [ ] **Step 1: Check the scripts against a scratch home** (`HOME=$(mktemp -d)`, seeded with a copy of the ghostty config and settings.json):
  - Run `install.sh`, then `jq -e '.hooks.PreToolUse[] | .hooks[] | select(.command|contains("ygg-emit"))' settings.json`. Expect exit 0.
  - Run `install.sh` a second time, then count the ygg-emit hooks. Each event must still have exactly one.
  - Run `uninstall.sh`. The settings and ghostty config come back byte-identical to the seeds (`cmp`).
- [ ] **Step 2: Run it for real.** Before running `install.sh` on the real home, ask the user: it restarts their terminals and edits `settings.json`. After the restart, confirm the following, and paste the observed results into the commit body:
  - `systemctl --user status yggd` is active.
  - In a new Claude Code session, a prompt makes Huginn pace, a `Read` makes Muninn hop, a `Bash` makes the veins pulse, and the end of the turn plays the sweep.
  - A permission prompt while you are on another workspace triggers the summons.
- [ ] **Step 3:** Commit `feat: install scripts, Claude Code hooks, protocol doc`.

---

## Self-review notes

- **Spec coverage:**
  - Schema and socket: Tasks 1 and 3.
  - Binding: Task 4.
  - Tracking and visibility: Tasks 5 and 6.
  - Perch geometry and lanes: Tasks 5, 6 and 7.
  - Summons levels (user choice B): Tasks 4 and 8.
  - Rendering and actor model: Task 7.
  - Palette and live reload: Tasks 5 and 6.
  - Claude hooks: Tasks 2 and 9.
  - Install and uninstall: Task 9.
  - The sprite-sheet path is deliberately not built (the spec's non-goal). The `Actor` trait is the seam for it.
- **Not covered by automated tests:** layer-shell behaviour, rendering and the Hyprland socket itself. These are checked by hand with screenshots in Tasks 6–9.

---

### Task 10: Agent-only padding through a Ghostty wrapper (amendment 2026-12-03)

The spec's "Amendment 2026-12-03" is the authority here. Install must stop editing the global Ghostty config; padding applies to agent terminals only.

**Files:**
- Create: `ghostty/ygg-ghostty` (the wrapper) and `ghostty/com.mitchellh.ghostty.desktop` (the override template)
- Modify: `install.sh`, `uninstall.sh`, `README.md`
- Test: `tests/wrapper_test.sh`, a bash test runnable with `bash tests/wrapper_test.sh`

**The wrapper `ygg-ghostty`:**
- POSIX bash, `exec`s the real binary.
- If any argument equals `--class=org.omarchy.agent`, insert `--window-padding-y=${YGG_PAD:-96},14` immediately before the first `-e`, or append it if there is no `-e`. Otherwise pass every argument through unchanged.
- The real binary is `${YGG_GHOSTTY_BIN:-/usr/bin/ghostty}`; the override exists for tests.
- Arguments with spaces must survive intact.

**The desktop override:**
- A copy of `/usr/share/applications/com.mitchellh.ghostty.desktop`, with both `Exec=` lines (the main one and the `new-window` action) changed to `<HOME>/.local/bin/ygg-ghostty --gtk-single-instance=true`. Expand `<HOME>` at install time.
- `TryExec=` points at the wrapper.
- Every other key is kept, including all `X-TerminalArg*` keys and `DBusActivatable`.
- Generate it at install time from the live system file with sed, so translations and upstream changes carry over. Fail with a clear message if the system file is missing.

**install.sh:**
- REMOVE the Ghostty config edit and its backup logic. The global `~/.config/ghostty/config` must never be touched.
- Install the wrapper to `~/.local/bin/ygg-ghostty`.
- Write the override to `${XDG_DATA_HOME:-$HOME/.local/share}/applications/com.mitchellh.ghostty.desktop`. If a file already exists there that install didn't write (no `# yggdrasil-pet` marker line), abort with a message and do not overwrite it.
- Run `update-desktop-database` on that directory if available.
- The pad value comes from `~/.config/yggdrasil-pet/config.toml` `pad` (default 96). The wrapper reads `YGG_PAD` from a one-line file `~/.config/yggdrasil-pet/pad` that install writes, so a config change doesn't need a wrapper edit.
- Replace the terminal-restart prompt with a printed note: "Close all agent terminals and open a new one from the bar button to pick up the padding." Do not restart terminals; that would kill running agent sessions, including the one installing this.

**uninstall.sh:**
- Remove the wrapper, the override (only if it carries the marker) and the pad file.
- Run `update-desktop-database`.
- It no longer touches the Ghostty config, except one migration step: if `~/.config/ghostty/config` contains exactly `window-padding-y = 96,14` AND the backup `config.bak-yggdrasil` exists, restore the line to the backup's value and say so. That covers a pre-amendment install.

**README:** the install and uninstall sections describe the new mechanism, the agent-only behaviour, the "close agent terminals" note, and the risk: "if Omarchy changes how agent terminals launch, the padding disappears; `yggd --debug` shows the band over text".

- [ ] **Step 1: Write the failing tests** `tests/wrapper_test.sh`, with a fake ghostty at `YGG_GHOSTTY_BIN` that prints its args one per line:
  - `agent_class_gets_padding_before_e`: args `--gtk-single-instance=true --class=org.omarchy.agent -e claude --x "a b"` → the padding arg sits right before `-e`, and `"a b"` stays one arg.
  - `plain_launch_untouched`: `--gtk-single-instance=true` → identical args.
  - `other_class_untouched`: `--class=foo -e sh` → identical.
  - `pad_env_respected`: with `YGG_PAD=80`, gives `--window-padding-y=80,14`.
- [ ] **Step 2:** Run `bash tests/wrapper_test.sh`. Expect FAIL (no wrapper yet).
- [ ] **Step 3:** Implement the wrapper, the template generation, and the install and uninstall changes.
- [ ] **Step 4:** Run `bash tests/wrapper_test.sh`. Expect PASS.
- [ ] **Step 5: Scratch-HOME round trip** with all skip switches set, seeded from COPIES of the real `~/.claude/settings.json` and `~/.config/ghostty/config`:
  - after install, the ghostty config is `cmp`-identical to the seed (never touched);
  - the override exists with the marker and both Exec lines pointing to the wrapper;
  - a second install is idempotent;
  - a pre-existing unmarked override aborts install;
  - uninstall leaves settings.json and the ghostty config `cmp`-identical to the seeds and removes the override and wrapper;
  - the migration step restores a pre-amendment padded config.
- [ ] **Step 6:** Commit `feat: agent-only padding through a ghostty wrapper`.
