#!/usr/bin/env bash
# Run inside a private D-Bus session with Xvfb. Advertise both backends
# simultaneously, as a Wayland session with XWayland would.
set -eu
runtime=$(mktemp -d)
export XDG_RUNTIME_DIR="$runtime"
export WAYLAND_DISPLAY=wayland-taskmanager
weston --backend=headless-backend.so --no-config --idle-time=0 --socket="$WAYLAND_DISPLAY" &
compositor=$!
trap 'kill "$compositor" 2>/dev/null || true; wait "$compositor" || true; rmdir "$runtime" 2>/dev/null || true' EXIT
for attempt in {1..100}; do
    if test -S "$runtime/$WAYLAND_DISPLAY"; then break; fi
    kill -0 "$compositor"
    sleep 0.1
done
test -S "$runtime/$WAYLAND_DISPLAY"
for backend in x11 wayland; do
    echo "Checking TaskManager on $backend"
    TASKMANAGER_CHECK_WINDOW="$backend" cargo test -p taskmanager-native --bin taskmanager linux_window_tray_and_meter -- --nocapture
done
