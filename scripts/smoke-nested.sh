#!/bin/sh
# Build and launch niri as a nested Wayland window for a quick manual smoke test.
# Do not use niri-session or --session here: nested niri must not modify the
# host compositor's systemd/D-Bus environment.
set -eu

repo_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$repo_root"

if [ -z "${WAYLAND_DISPLAY:-}" ]; then
    echo "error: no Wayland session detected (WAYLAND_DISPLAY is unset)" >&2
    exit 1
fi

profile=release
if [ "${1:-}" = "--debug" ]; then
    profile=debug
    shift
fi

case "$profile" in
    release)
        cargo build --release
        binary=./target/release/niri
        ;;
    debug)
        cargo build
        binary=./target/debug/niri
        ;;
esac

echo "Starting nested niri from $binary"
echo "Use Alt as Mod by default; Alt+Shift+E quits the nested compositor."
exec "$binary" "$@"
