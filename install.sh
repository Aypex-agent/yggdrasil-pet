#!/usr/bin/env bash
# Install yggdrasil-pet. Idempotent. See README.md for the YGG_* switches.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CFG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
BIN_DIR="$HOME/.local/bin"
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

# 2b. Raven art (if the repo ships it), replacing any older copy.
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
if [ -d "$ROOT/assets/art" ]; then
    rm -rf "$DATA_HOME/yggdrasil-pet/art"
    mkdir -p "$DATA_HOME/yggdrasil-pet"
    cp -r "$ROOT/assets/art" "$DATA_HOME/yggdrasil-pet/art"
fi

# 3. Agent-only padding: a Ghostty wrapper plus a per-user desktop entry that
#    overrides the system one. The global Ghostty config is never touched.
SYS_DESKTOP=/usr/share/applications/com.mitchellh.ghostty.desktop
APP_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
OVERRIDE="$APP_DIR/com.mitchellh.ghostty.desktop"
MARKER='# yggdrasil-pet'
if [ ! -f "$SYS_DESKTOP" ]; then
    echo "missing $SYS_DESKTOP; is Ghostty installed? Cannot build the agent-padding entry." >&2
    exit 1
fi
if [ -e "$OVERRIDE" ] && ! grep -qxF "$MARKER" "$OVERRIDE"; then
    echo "$OVERRIDE exists and was not written by yggdrasil-pet; refusing to overwrite it." >&2
    echo "Move it aside and rerun install.sh." >&2
    exit 1
fi
install -m 755 "$ROOT/ghostty/ygg-ghostty" "$BIN_DIR/ygg-ghostty"
pad="$(sed -n 's/^[[:space:]]*pad[[:space:]]*=[[:space:]]*\([0-9][0-9]*\).*/\1/p' "$CONF_DIR/config.toml" | head -n1)"
echo "${pad:-96}" > "$CONF_DIR/pad"
mkdir -p "$APP_DIR"
home_esc="$(printf '%s' "$HOME" | sed 's/[&|\\]/\\&/g')"
sed -e "1i $MARKER" \
    -e "s|^TryExec=.*|TryExec=$home_esc/.local/bin/ygg-ghostty|" \
    -e "s|^Exec=ghostty --gtk-single-instance=true|Exec=$home_esc/.local/bin/ygg-ghostty --gtk-single-instance=true|" \
    "$SYS_DESKTOP" > "$OVERRIDE.tmp"
mv "$OVERRIDE.tmp" "$OVERRIDE"
if command -v update-desktop-database >/dev/null; then update-desktop-database "$APP_DIR" || true; fi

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

echo "Close all agent terminals and open a new one from the bar button to pick up the padding."
echo "yggdrasil-pet installed."
