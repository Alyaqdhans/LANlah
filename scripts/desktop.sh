#!/usr/bin/env bash
# Runs something on a Linux desktop that nobody sees or hears, with a screen, speakers
# and PipeWire. Tests that find none of this leave out what needs it.
#
#     scripts/desktop.sh cargo test --workspace
#
# Needs xvfb, dbus, pipewire, pipewire-pulse and wireplumber.
set -euo pipefail

if [ -z "${LANLAH_DESKTOP:-}" ]; then
    # A session bus and folders of its own, so that nothing of a real desktop is
    # touched.
    LANLAH_DESKTOP=$(mktemp -d)
    trap 'rm -rf "$LANLAH_DESKTOP"' EXIT
    export LANLAH_DESKTOP XDG_RUNTIME_DIR="$LANLAH_DESKTOP/run" XDG_STATE_HOME="$LANLAH_DESKTOP"
    mkdir -m 700 "$XDG_RUNTIME_DIR"
    unset WAYLAND_DISPLAY XDG_SESSION_TYPE PULSE_SERVER
    # The screen would start over whenever the last program leaves it, and turn away whoever
    # comes in that moment. A driver of a graphics card is such a guest: it looks at the
    # screen and leaves again, just before LANlah comes for its window.
    screen="-screen 0 1600x1000x24 -noreset"
    dbus-run-session -- xvfb-run --auto-servernum --server-args="$screen" "$0" "$@"
    exit
fi

started=()
trap 'kill "${started[@]}" 2> /dev/null || true' EXIT
for program in pipewire wireplumber pipewire-pulse; do
    "$program" > "$LANLAH_DESKTOP/$program.log" 2>&1 &
    started+=($!)
done
# The first who asks may be too early.
for _ in $(seq 50); do
    [ -S "$XDG_RUNTIME_DIR/pulse/native" ] && [ -S "$XDG_RUNTIME_DIR/pipewire-0" ] && break
    sleep 0.1
done
sleep 1
"$@"
