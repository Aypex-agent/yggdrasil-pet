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

# Agent padding: wrapper, desktop override (only if ours), pad file.
APP_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
OVERRIDE="$APP_DIR/com.mitchellh.ghostty.desktop"
if [ -f "$OVERRIDE" ] && grep -qxF '# yggdrasil-pet' "$OVERRIDE"; then
    rm -f "$OVERRIDE"
elif [ -e "$OVERRIDE" ]; then
    echo "note: $OVERRIDE is not ours; left in place"
fi
rm -f "$BIN_DIR/ygg-ghostty" "$CFG_HOME/yggdrasil-pet/pad"
if command -v update-desktop-database >/dev/null && [ -d "$APP_DIR" ]; then
    update-desktop-database "$APP_DIR" || true
fi

# Migration: a pre-amendment install edited the global Ghostty config.
if [ -f "$GHOSTTY" ] && [ -f "$GHOSTTY.bak-yggdrasil" ] && grep -qx 'window-padding-y = 96,14' "$GHOSTTY"; then
    orig="$(grep -m1 '^window-padding-y' "$GHOSTTY.bak-yggdrasil" || true)"
    if [ -n "$orig" ]; then
        orig_esc="$(printf '%s' "$orig" | sed 's/[&|\\]/\\&/g')"
        sed -i "s|^window-padding-y = 96,14\$|$orig_esc|" "$GHOSTTY"
        echo "restored '$orig' in $GHOSTTY (pre-amendment install)"
        cmp -s "$GHOSTTY" "$GHOSTTY.bak-yggdrasil" && rm -f "$GHOSTTY.bak-yggdrasil"
    fi
fi

# Raven art.
rm -rf "${XDG_DATA_HOME:-$HOME/.local/share}/yggdrasil-pet/art"
rmdir "${XDG_DATA_HOME:-$HOME/.local/share}/yggdrasil-pet" 2>/dev/null || true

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

echo "yggdrasil-pet uninstalled. Config kept in $CFG_HOME/yggdrasil-pet."
