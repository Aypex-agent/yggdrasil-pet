# yggdrasil-pet

![The perch: Huginn and Muninn on the Yggdrasil branch at the top of an agent terminal](docs/visual-history/2026-12-03-03-paper-doll-art-fullwidth.png)

`yggd` is a Wayland overlay daemon for Hyprland and Omarchy. It draws Odin's
ravens, Huginn and Muninn, on a cyber-Yggdrasil branch in the top padding of
the focused Omarchy agent terminal, and animates them to show what the coding
agent in that terminal is doing: thinking, reading, running a tool, finishing,
failing, or waiting for you. When an agent needs you while you are somewhere
else, a raven head peeks up from a screen corner on whatever workspace you are
on, followed by a flyby. Claude Code is wired up through hooks; any other agent
can report state over a Unix datagram socket. The ravens are pixel-art
paper-doll sprites generated with ComfyUI and animated in code.

## What the ravens show

The perch shows the state of the agent bound to the focused agent terminal. If
no agent is bound, the ravens idle. (Source: `crates/ygg-core/src/session.rs`,
`crates/yggd/src/draw/raven.rs`, `crates/yggd/src/draw/branch.rs`.)

| State | Ravens and branch |
|-------|-------------------|
| `idle` | Both ravens perched. The branch veins and runes are dim. |
| `thinking` | Huginn paces, Muninn watches. The runes along the branch light in Huginn's colour. |
| `memory_read` | Muninn hops, Huginn watches. The runes light in Muninn's colour. |
| `tool_exec` | Both ravens watch while pulses run along the branch veins. Drawn at no more than 30 fps. |
| `complete` | A bright sweep runs along the branch, then the perch returns to idle after 3 s. |
| `error` | The veins flicker in the error colour and the ravens ruffle; back to idle after 3 s. |
| `attention` | The agent needs you (a permission prompt or a question). In the focused terminal both ravens flare. From any other window it starts a summons, below. |
| `waiting` | The agent finished and is waiting for the next prompt. Shows as idle on the perch; from another window it plays one corner peek. |

An agent that is interrupted sends no stop event, so a thinking or
memory-reading state with no event for `stale_thinking_s` (180 s) and a running
tool with none for `stale_tool_s` (600 s) are shown as idle. The perch is hidden
for fullscreen windows.

Claude Code hooks map to these states in `crates/ygg-core/src/claude.rs`:
`UserPromptSubmit` and `PostToolUse` give `thinking`; `PreToolUse` gives
`memory_read` for `Read`, `Grep`, `Glob`, `NotebookRead`, `WebFetch` and
`WebSearch` and `tool_exec` for everything else; `PreCompact` gives
`memory_read`; `PostToolUseFailure` and `StopFailure` give `error`;
`PermissionRequest` and permission or input-needed notifications give
`attention`; an idle-prompt notification gives `waiting`; `Stop` gives
`complete`; `SessionStart` gives `idle`; `SessionEnd` forgets the session.

### Summons

When a session that is not in the focused window reports `attention`, `yggd`
opens a click-through overlay on the Overlay layer of the focused monitor, on
whatever workspace you are viewing. A raven peeks up from a bottom corner (1.8 s), pauses, then a raven
flies across that corner (starting 2.8 s in, ending 4.0 s). If you have not
focused the window, the summons repeats 90 s later, up to three in total; from
the second one the peeking raven also pecks at the screen edge. Any new event
from the session other than another `attention`, or focusing its window, cancels
the repeats. `waiting` plays
a single peek with no flyby and no repeat. Summons work for sessions with no
terminal window too, as long as the agent sends the event.

## Requirements

- Hyprland. `yggd` reads window state from Hyprland's IPC socket
  (`HYPRLAND_INSTANCE_SIGNATURE`) and does not support other compositors.
- Omarchy's agent terminal, which opens Ghostty with window class
  `org.omarchy.agent`. Only windows with that class get a perch.
- Ghostty, and a compositor that supports the wlr layer-shell protocol.
- GTK 4 (4.12 or newer, the `v4_12` feature is enabled), `gtk4-layer-shell`
  and Cairo, with their development files. The Rust crates `gtk4`,
  `gtk4-layer-shell` and `cairo-rs` link to them. Rendering is CPU-only
  (`GSK_RENDERER=cairo`), so no GPU context is used.
- A Rust toolchain that supports edition 2024 and the locked dependencies
  (Rust 1.93 or newer, which `gtk4-layer-shell` 0.9.0 requires), with `cargo`.
- `jq`, which `install.sh` uses to edit `~/.claude/settings.json`.
- Optional, only to regenerate the art: Python 3.10+ with
  [uv](https://docs.astral.sh/uv/) for `tools/art`, and a ComfyUI install to
  produce the source images. Neither is needed to build or run `yggd`; the
  generated art is in `assets/art/`.

## Install

```
./install.sh
```

This builds with cargo, installs `yggd`, `ygg-emit` and the `ygg-ghostty`
wrapper to `~/.local/bin`, creates `~/.config/yggdrasil-pet/config.toml` if
absent, writes the `pad` value from it to `~/.config/yggdrasil-pet/pad`,
installs and enables the `yggd` systemd user unit, and adds `ygg-emit --claude`
hooks for 11 Claude Code events to `~/.claude/settings.json` (backup:
`settings.json.bak-yggdrasil`). Existing hooks are left alone, and events that
already have a `ygg-emit` hook are skipped.

Padding is agent-only. Ghostty's own config is never edited. Install generates
`$XDG_DATA_HOME/applications/com.mitchellh.ghostty.desktop` (default
`~/.local/share/applications`) from the system entry, with `Exec=` and
`TryExec=` pointing at `ygg-ghostty`. The wrapper adds
`--window-padding-y=<pad>,14` only when the launch has
`--class=org.omarchy.agent`; every other Ghostty launch passes through
unchanged. Install aborts if that desktop file exists and was not written by
yggdrasil-pet (it lacks the `# yggdrasil-pet` marker line).

Terminals are not restarted, since that would kill running agent sessions.
Close all agent terminals and open a new one from the bar button to pick up the
padding.

Risk: if Omarchy changes how agent terminals launch (the class, or bypassing
`xdg-terminal-exec` and this desktop entry), the padding disappears;
`yggd --debug` shows the band over text.

## Uninstall

```
./uninstall.sh
```

Removes only `ygg-emit` hooks, the wrapper, the desktop override (only if it
carries the marker) and the pad file, disables and removes the unit, and
deletes the binaries. The config directory is kept. As a migration for installs
made before agent-only padding, if `~/.config/ghostty/config` still has
`window-padding-y = 96,14` and `config.bak-yggdrasil` exists, that line is
restored to the backup's value.

## Environment switches

| Variable | Effect |
|----------|--------|
| `YGG_SKIP_SYSTEMD=1` | Skip every `systemctl` call. |
| `YGG_SKIP_BUILD=1` | Skip `cargo build`; copy from `target/release` if present. |
| `YGG_ASSUME_YES`, `YGG_NO_RESTART` | Accepted but unused; install never restarts terminals. |

All paths derive from `$HOME`, `$XDG_CONFIG_HOME` (default `$HOME/.config`) and `$XDG_DATA_HOME` (default `$HOME/.local/share`),
so a scratch `HOME=$(mktemp -d)` test has no side effects with these switches.

## Configuration

`$XDG_CONFIG_HOME/yggdrasil-pet/config.toml` (default
`~/.config/yggdrasil-pet/config.toml`), where `install.sh` puts it; every key is optional.

| Key | Default | Meaning |
|-----|---------|---------|
| `pad` | `96` | Height of the overlay band, px; the band is inside the agent terminal's top padding and must match it. The branch is the bottom half, the headroom the top half. |
| `offset_y` | `0` | Vertical nudge of the band, px (negative is up). |
| `fps_active` | `60` | Frame rate while an agent is active. |
| `fps_idle` | `30` | Frame rate while idle (hidden uses 0). |
| `ease_ms` | `380` | Ease time toward a window's new position, matching Omarchy's default window animation (easeOutQuint, speed 3.79); 0 snaps. |
| `stale_thinking_s` | `180` | Seconds without an event before thinking or memory reading shows as idle. |
| `stale_tool_s` | `600` | Seconds without an event before a running tool shows as idle. |
| `art_dir` | unset | Directory with the paper-doll art (see Art); a leading `~/` is your home. Unset searches `$XDG_DATA_HOME/yggdrasil-pet/art`, then `~/.local/share/yggdrasil-pet/art`. |
| `lanes` | `[]` | `[start, end]` monitor x-ranges of the bar's gaps that ravens may fly up through; empty means no flight into the bar. |

See `config/config.example.toml`.

## Art

The ravens and branch can be drawn from PNG paper-doll art instead of the
procedural shapes. `install.sh` copies `assets/art/` (when the repo has it) to
`$XDG_DATA_HOME/yggdrasil-pet/art` (default `~/.local/share/yggdrasil-pet/art`),
replacing the old copy; `uninstall.sh` removes it. `art_dir` in the config
overrides the location. The set is a `parts.json` manifest plus PNGs; the format
is in [docs/art-format.md](docs/art-format.md) and the pipeline that generates
it is in `tools/art/README.md`.

`yggd` loads the art once at start-up. The raven and the branch fall back to the
procedural look independently: if there is no art directory (one line:
`yggd: no art directory found; using procedural raven and branch`) or a half is
invalid, one line is logged (`yggd: art <dir>: <reason>; using procedural <raven|branch>`)
and that half is drawn procedurally. Deleting the art directory returns both to
procedural.

## Debug and demo

- `yggd --debug` draws the flight lanes (if any) and the band geometry for tuning.
- `yggd --demo` cycles every state with a fake session at a fixed placement.

## Reporting state from other agents

Any agent that can write one JSON datagram to `$XDG_RUNTIME_DIR/yggdrasil-pet.sock`
can drive the ravens. `ygg-emit <event>` does it from a shell. The schema,
event names and a Python example are in [docs/protocol.md](docs/protocol.md).
Send `pid` so the event binds to the agent's terminal window.

## Art pipeline

The art is generated in ComfyUI, then cut, reduced to a shared palette and
packed by the `ygg-art` tool (Python, no GPU). The pipeline is documented in
[tools/art/README.md](tools/art/README.md); the directory layout and
`parts.json` format that `yggd` loads are in
[docs/art-format.md](docs/art-format.md); the design and choices are in
[docs/design/raven-art.md](docs/design/raven-art.md).

## Documentation

| File | Contents |
|------|----------|
| [docs/design/yggdrasil-pet.md](docs/design/yggdrasil-pet.md) | Overall design: goals, process layout, socket, window binding. |
| [docs/design/raven-art.md](docs/design/raven-art.md) | Paper-doll art design. |
| [docs/protocol.md](docs/protocol.md) | Event socket protocol and `ygg-emit`. |
| [docs/art-format.md](docs/art-format.md) | Art set format. |
| [tools/art/README.md](tools/art/README.md) | Art generation tool. |
| [docs/research/](docs/research/) | Research notes on the ComfyUI pipeline. |
| [docs/visual-history/](docs/visual-history/README.md) | Screenshots of the perch as the art changed. |
| [docs/porting.md](docs/porting.md) | Brief for the planned Omalauncher port (see below). |
| `config/config.example.toml` | Annotated default configuration. |

## Known limits

- Hyprland only. There is no support for other compositors.
- Only Omarchy agent terminals (class `org.omarchy.agent`) get a perch. A plain
  Ghostty window gets no padding and no band; an agent there still plays
  summons for `attention` and `waiting`, but its state never shows on a perch.
- Padding is applied by a launch wrapper, so existing agent terminals need to
  be closed and reopened after install. If Omarchy changes how agent terminals
  launch, the padding disappears (see Install).
- Events bind to a window by walking the sender's process ancestry, so an agent
  must send a `pid`; agents over SSH or inside tmux are not handled.
- Flight into the bar only works where you list gaps in `lanes`; by default the
  ravens stay inside the band.
- Claude Code hooks are installed by `install.sh`; other agents need their own
  sender.

## Planned: Omalauncher port

A port to the Omalauncher Android launcher is planned. Its brief will live at
[docs/porting.md](docs/porting.md).

## License

MIT. See [LICENSE](LICENSE).
