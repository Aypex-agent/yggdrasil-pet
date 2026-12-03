# yggdrasil-pet

A Wayland (Hyprland) overlay daemon that draws Odin's ravens, Huginn and
Muninn, on a branch above your terminal windows and animates them to show what
your coding agents are doing: thinking, reading, running tools, finishing,
failing, or waiting for you. Agents report state over a Unix datagram socket;
Claude Code is wired up through hooks and the `ygg-emit` sender.

## Install

```
./install.sh
```

This builds with cargo, installs `yggd` and `ygg-emit` to `~/.local/bin`,
creates `~/.config/yggdrasil-pet/config.toml` if absent, sets Ghostty's
`window-padding-y = 14` to `96,14` (backup: `config.bak-yggdrasil`), installs
and enables the `yggd` systemd user unit, and adds `ygg-emit --claude` hooks
for 11 Claude Code events to `~/.claude/settings.json` (backup:
`settings.json.bak-yggdrasil`). Existing hooks are left alone, and events that
already have a `ygg-emit` hook are skipped. The script asks before running
`omarchy-restart-terminal`, which closes all terminal windows.

## Uninstall

```
./uninstall.sh
```

Removes only `ygg-emit` hooks, restores the Ghostty padding line, disables and
removes the unit, and deletes the binaries. The config directory is kept.

## Environment switches

| Variable | Effect |
|----------|--------|
| `YGG_SKIP_SYSTEMD=1` | Skip every `systemctl` call. |
| `YGG_SKIP_BUILD=1` | Skip `cargo build`; copy from `target/release` if present. |
| `YGG_ASSUME_YES=1` | Restart terminals without prompting. |
| `YGG_NO_RESTART=1` | Never restart terminals. |

All paths derive from `$HOME` and `$XDG_CONFIG_HOME` (default `$HOME/.config`),
so a scratch `HOME=$(mktemp -d)` test has no side effects with these switches.

## Configuration

`~/.config/yggdrasil-pet/config.toml`; every key is optional.

| Key | Default | Meaning |
|-----|---------|---------|
| `pad` | `96` | Height of the overlay band above the terminal, px. |
| `offset_y` | `0` | Vertical nudge of the band, px (negative is up). |
| `fps_active` | `60` | Frame rate while an agent is active. |
| `fps_idle` | `30` | Frame rate while idle (hidden uses 0). |
| `ease_ms` | `150` | Ease time toward a window's new position; 0 snaps. |
| `lanes` | `[]` | `[start, end]` pixel pairs the ravens may walk; empty is full width. |

See `config/config.example.toml`.

## Debug and demo

- `yggd --debug` draws the lanes and geometry for tuning.
- `yggd --demo` cycles every state with a fake session at a fixed placement.

## Protocol

Other agents (Pi, Hermes, scripts) can send events directly. See
[docs/protocol.md](docs/protocol.md).
