#!/usr/bin/env bash
# Start a trusted build in a temporary desktop session.
set -euo pipefail
binary=$(realpath "${1:?Specify the path to the matterflow executable}")
test -x "$binary"
profile=$(mktemp -d)
trap 'rm -rf "$profile"' EXIT
unset WAYLAND_DISPLAY WAYLAND_SOCKET GNOME_KEYRING_CONTROL DBUS_SESSION_BUS_ADDRESS
export HOME=$profile XDG_RUNTIME_DIR="$profile/run" XDG_DATA_HOME="$profile/data"
export XDG_CONFIG_HOME="$profile/config" XDG_CACHE_HOME="$profile/cache" XDG_STATE_HOME="$profile/state"
export XDG_SESSION_TYPE=x11 LIBGL_ALWAYS_SOFTWARE=1
mkdir -m 700 "$XDG_RUNTIME_DIR"
timeout 40 dbus-run-session -- xvfb-run -a -s '-screen 0 1280x900x24 -nolisten tcp' bash -seu -- "$binary" <<'SESSION'
printf '%s' test-only | gnome-keyring-daemon --unlock --components=secrets >/dev/null
"$1" &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
id=$(timeout 20 xdotool search --sync --onlyvisible --name '^MatterFlow' | head -1)
test -n "$id"
sleep 2
timeout 5 "$1"
test "$(xdotool search --onlyvisible --name '^MatterFlow' | wc -l)" = 1
kill -0 "$pid"
echo "MatterFlow X11 OK"
SESSION
