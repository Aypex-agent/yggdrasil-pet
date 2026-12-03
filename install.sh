#!/usr/bin/env bash
# Install yggdrasil-pet. Idempotent. See README.md for the YGG_* switches.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CFG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
BIN_DIR="$HOME/.local/bin"
GHOSTTY="$CFG_HOME/ghostty/config"
SETTINGS="$HOME/.claude/settings.json"
UNIT_DIR="$CFG_HOME/systemd/user"
CONF_DIR="$CFG_HOME/yggdrasil-pet"
EVENTS=(SessionStart UserPromptSubmit PreToolUse PostToolUse PostToolUseFailure
        PermissionRequest Notification PreCompact Stop StopFailure SessionEnd)

command -v jq >/dev/null || { echo "jq is required" >&2; exit 1; }

# 1. Build and install binaries.
if [ "${YGG_SKIP_BUILD:-}" != 1 ]; then
    (cd "$ROOT" && cargo build --release)
fi
mkdir -p "$BIN_DIR"
for b in yggd ygg-emit; do
    if [ -f "$ROOT/target/release/$b" ]; then
        install -m 755 "$ROOT/target/release/$b" "$BIN_DIR/$b"
    elif [ "${YGG_SKIP_BUILD:-}" = 1 ]; then
        echo "note: $ROOT/target/release/$b missing, skipped (YGG_SKIP_BUILD=1)"
    else
        echo "build did not produce $b" >&2; exit 1
    fi
done

# 2. Config, only if absent.
mkdir -p "$CONF_DIR"
[ -e "$CONF_DIR/config.toml" ] || cp "$ROOT/config/config.example.toml" "$CONF_DIR/config.toml"

# 3. Ghostty padding (headroom above the terminal for the overlay band).
changed_ghostty=0
if [ -f "$GHOSTTY" ] && grep -qx 'window-padding-y = 14' "$GHOSTTY"; then
    [ -e "$GHOSTTY.bak-yggdrasil" ] || cp -p "$GHOSTTY" "$GHOSTTY.bak-yggdrasil"
    sed -i 's/^window-padding-y = 14$/window-padding-y = 96,14/' "$GHOSTTY"
    changed_ghostty=1
elif [ -f "$GHOSTTY" ] && grep -qx 'window-padding-y = 96,14' "$GHOSTTY"; then
    echo "ghostty padding already set"
else
    echo "note: no 'window-padding-y = 14' line in $GHOSTTY; set window-padding-y manually" >&2
fi

# 4. systemd user unit.
mkdir -p "$UNIT_DIR"
cp "$ROOT/systemd/yggd.service" "$UNIT_DIR/yggd.service"
if [ "${YGG_SKIP_SYSTEMD:-}" != 1 ]; then
    systemctl --user daemon-reload
    systemctl --user enable --now yggd
fi

# 5. Claude Code hooks.
if [ -f "$SETTINGS" ]; then
    [ -e "$SETTINGS.bak-yggdrasil" ] || cp -p "$SETTINGS" "$SETTINGS.bak-yggdrasil"
else
    mkdir -p "$(dirname "$SETTINGS")"
    echo '{}' > "$SETTINGS"
fi
events_json="$(printf '%s\n' "${EVENTS[@]}" | jq -R . | jq -s .)"
tmp="$(mktemp "$SETTINGS.XXXXXX")"
jq --argjson events "$events_json" --arg cmd "$BIN_DIR/ygg-emit --claude" '
  .hooks = (.hooks // {})
  | reduce $events[] as $e (.;
      if any(.hooks[$e][]?.hooks[]?; (.command // "") | contains("ygg-emit"))
      then .
      else .hooks[$e] = ((.hooks[$e] // []) + [{"hooks":[{"type":"command","command":$cmd,"timeout":5}]}])
      end)
' "$SETTINGS" > "$tmp"
chmod --reference="$SETTINGS" "$tmp"
mv "$tmp" "$SETTINGS"

# Terminal restart (closes the user's terminals, so ask).
if [ "$changed_ghostty" = 1 ] && [ "${YGG_NO_RESTART:-}" != 1 ]; then
    if [ "${YGG_ASSUME_YES:-}" = 1 ]; then
        ans=y
    else
        printf 'Restart terminals now to apply padding? This CLOSES all terminal windows. [y/N] '
        read -r ans || ans=n
    fi
    case "$ans" in
        y|Y) omarchy-restart-terminal ;;
        *)   echo "Skipped. Restart terminals later to apply the padding." ;;
    esac
fi
echo "yggdrasil-pet installed."
