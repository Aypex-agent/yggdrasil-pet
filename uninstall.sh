#!/usr/bin/env bash
# Reverse install.sh. Leaves the config directory in place.
set -euo pipefail

CFG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
BIN_DIR="$HOME/.local/bin"
GHOSTTY="$CFG_HOME/ghostty/config"
SETTINGS="$HOME/.claude/settings.json"
UNIT_DIR="$CFG_HOME/systemd/user"

command -v jq >/dev/null || { echo "jq is required" >&2; exit 1; }

# Hooks: remove only ygg-emit hook objects, then empty entries, then empty events.
if [ -f "$SETTINGS" ]; then
    tmp="$(mktemp "$SETTINGS.XXXXXX")"
    jq '
      if .hooks then
        .hooks |= (
          with_entries(
            .value |= (
              map(.hooks |= map(select((.command // "") | contains("ygg-emit") | not)))
              | map(select((.hooks // []) | length > 0))
            )
          )
          | with_entries(select(.value | length > 0))
        )
      else . end
    ' "$SETTINGS" > "$tmp"
    chmod --reference="$SETTINGS" "$tmp"
    mv "$tmp" "$SETTINGS"
    # If the reversed content equals the backup semantically, restore the
    # backup so the original bytes (formatting) come back exactly.
    if [ -f "$SETTINGS.bak-yggdrasil" ]; then
        if [ "$(jq -S . "$SETTINGS")" = "$(jq -S . "$SETTINGS.bak-yggdrasil")" ]; then
            cp -p "$SETTINGS.bak-yggdrasil" "$SETTINGS"
            rm -f "$SETTINGS.bak-yggdrasil"
        else
            echo "note: $SETTINGS changed since install; backup kept at $SETTINGS.bak-yggdrasil"
        fi
    fi
fi

# Ghostty padding.
if [ -f "$GHOSTTY" ]; then
    sed -i 's/^window-padding-y = 96,14$/window-padding-y = 14/' "$GHOSTTY"
    if [ -f "$GHOSTTY.bak-yggdrasil" ] && cmp -s "$GHOSTTY" "$GHOSTTY.bak-yggdrasil"; then
        rm -f "$GHOSTTY.bak-yggdrasil"
    fi
fi

# systemd unit.
if [ "${YGG_SKIP_SYSTEMD:-}" != 1 ]; then
    systemctl --user disable --now yggd 2>/dev/null || true
fi
rm -f "$UNIT_DIR/yggd.service"
if [ "${YGG_SKIP_SYSTEMD:-}" != 1 ]; then
    systemctl --user daemon-reload
fi

# Binaries.
rm -f "$BIN_DIR/yggd" "$BIN_DIR/ygg-emit"

echo "yggdrasil-pet uninstalled. Config kept in $CFG_HOME/yggdrasil-pet. Restart terminals to apply padding."
