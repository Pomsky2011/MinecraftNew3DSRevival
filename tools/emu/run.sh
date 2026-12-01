#!/bin/sh
# Run the client in Azahar until it exits or the time is up. Nothing here captures the screen:
# spectacle takes the whole desktop, other windows included, so it is not used.
# usage: tools/emu/run.sh [seconds]   (default 60)
# With start.txt (tools/emu/sync.sh writes it) the app starts in the world mode by itself.
set -eu
cd "$(dirname "$0")/../.."
SECS="${1:-60}"
X="target/armv6k-nintendo-3ds/release/n3dsr-client.3dsx"
[ -f "$X" ] || { echo "no $X: cargo 3ds build -p n3dsr-client --release first" >&2; exit 1; }
timeout "$SECS" flatpak run org.azahar_emu.Azahar -w "$PWD/$X" || true
