# yggdrasil-pet

A Wayland (Hyprland) overlay daemon that draws Odin's ravens, Huginn and
Muninn, on a branch in the top padding of the focused Omarchy agent terminal
(window class `org.omarchy.agent`; plain Ghostty windows are left alone) and
animates them to show what your coding agents are doing: thinking, reading, running tools, finishing,
failing, or waiting for you. Agents report state over a Unix datagram socket;
Claude Code is wired up through hooks and the `ygg-emit` sender.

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
| `ease_ms` | `380` | Ease time toward a window's new position, matching Hyprland's default window animation (easeOutQuint, speed 3.79); 0 snaps. |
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
procedural look independently: if the art is missing, or either half is invalid,
one line is logged (`yggd: art <dir>: <reason>; using procedural <raven|branch>`)
and that half is drawn procedurally. Deleting the art directory returns both to
procedural.

## Debug and demo

- `yggd --debug` draws the flight lanes (if any) and the band geometry for tuning.
- `yggd --demo` cycles every state with a fake session at a fixed placement.

## Protocol

Other agents (Pi, Hermes, scripts) can send events directly. See
[docs/protocol.md](docs/protocol.md).
