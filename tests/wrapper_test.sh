#!/usr/bin/env bash
# Tests for ghostty/ygg-ghostty using a fake ghostty that prints its args.
set -u
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WRAP="$ROOT/ghostty/ygg-ghostty"
TMP="$(mktemp -d)"; trap 'rm -rf "$TMP"' EXIT
FAKE="$TMP/ghostty"
printf '#!/usr/bin/env bash\nfor a in "$@"; do printf "%%s\\n" "$a"; done\n' > "$FAKE"
chmod +x "$FAKE"
export XDG_CONFIG_HOME="$TMP/cfg"; unset YGG_PAD
fail=0
run() { YGG_GHOSTTY_BIN="$FAKE" "$WRAP" "$@"; }
check() { # name expected actual
    if [ "$2" = "$3" ]; then echo "PASS $1"; else echo "FAIL $1"; echo "  expected: $2"; echo "  actual:   $3"; fail=1; fi
}
nl=$'\n'
check agent_class_gets_padding_before_e \
    "--gtk-single-instance=true${nl}--class=org.omarchy.agent${nl}--window-padding-y=96,14${nl}-e${nl}claude${nl}--x${nl}a b" \
    "$(run --gtk-single-instance=true --class=org.omarchy.agent -e claude --x "a b")"
check agent_class_without_e_appends \
    "--class=org.omarchy.agent${nl}--window-padding-y=96,14" \
    "$(run --class=org.omarchy.agent)"
check plain_launch_untouched \
    "--gtk-single-instance=true" "$(run --gtk-single-instance=true)"
check other_class_untouched \
    "--class=foo${nl}-e${nl}sh" "$(run --class=foo -e sh)"
check pad_env_respected \
    "--class=org.omarchy.agent${nl}--window-padding-y=80,14${nl}-e${nl}sh" \
    "$(YGG_PAD=80 run --class=org.omarchy.agent -e sh)"
exit $fail
