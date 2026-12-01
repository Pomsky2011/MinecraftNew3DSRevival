#!/bin/sh
# Copy the converted data and a slice of a test world into Azahar's emulated SD card.
# usage: tools/emu/sync.sh [world dir] [cx cz radius]   (defaults: the "N3DSR command test" world, 0 0 3)
set -eu
cd "$(dirname "$0")/../.."
SD="$HOME/.var/app/org.azahar_emu.Azahar/data/azahar-emu/sdmc/3ds/n3dsr"
WORLD="${1:-$HOME/.local/share/PrismLauncher/instances/Fabulously Optimized/minecraft/saves/N3DSR command test}"
CX="${2:-0}"; CZ="${3:-0}"; R="${4:-3}"

mkdir -p "$SD/1.21.11" "$SD/saves/test/region"
# music/ is large and the world view doesn't need it; sounds.bin and effects.bin stay.
rsync -a --delete --exclude music/ assets/1.21.11/romfs/ "$SD/1.21.11/"

# only the regions the view (plus the one-chunk ring the client reads) touches
for rz in $(( (CZ - R - 1) >> 5 )) $(( (CZ + R + 1) >> 5 )); do
  for rx in $(( (CX - R - 1) >> 5 )) $(( (CX + R + 1) >> 5 )); do
    f="$WORLD/region/r.$rx.$rz.mca"
    [ -f "$f" ] && cp -u "$f" "$SD/saves/test/region/"
  done
done
cp -u "$WORLD/level.dat" "$SD/saves/test/"
echo "$CX $CZ $R" > "$SD/saves/test/view.txt"
echo world > "$SD/start.txt"   # the client starts in world mode (rm it to get the viewer)
echo "synced to $SD (view $CX $CZ $R)"
