#!/usr/bin/env bash
# Renders the MSIX (Microsoft Store) visual assets into packaging/windows/msix/Assets/ from the
# same sources as render-desktop.sh: icon-small.svg up to 32 px, the desktop framing of icon.svg
# (hicolor/scalable/apps/app.xpdt.filewinch.svg) from 44 px. Every PNG has a transparent background.
#   Square44x44Logo   app list, taskbar, Start: scale-100/200, targetsize-16/24/32/48/256 and their
#                     _altform-unplated twins (the same artwork: the cream tile is its own plate)
#   Square150x150Logo, Wide310x150Logo   tiles: the icon centred with padding, scale-100/200
#   StoreLogo         50x50, scale-100/200
# Each logo also gets an unqualified file (its scale-100 size): the manifest names those, and
# without a resources.pri (made only by MakePri.exe on Windows) Windows uses them as they are.
# Needs: rsvg-convert (brew install librsvg), ImageMagick 7 `magick` (brew install imagemagick).
# The outputs are kept in the repo, so scripts/package-msix.sh never needs this script.
set -euo pipefail
cd "$(dirname "$0")"
for t in rsvg-convert magick; do
  command -v "$t" >/dev/null || { echo "render-msix.sh: $t not found" >&2; exit 1; }
done

small=icon-small.svg
large=hicolor/scalable/apps/app.xpdt.filewinch.svg
out=../../packaging/windows/msix/Assets
mkdir -p "$out"

icon() {   # icon <pixels> <file>: the icon filling a square canvas
  local src=$large
  [ "$1" -le 32 ] && src=$small
  rsvg-convert -w "$1" -h "$1" "$src" -o "$out/$2"
}
tile() {   # tile <width> <height> <icon pixels> <file>: the icon centred on a transparent canvas
  local src=$large
  [ "$3" -le 32 ] && src=$small
  rsvg-convert -w "$3" -h "$3" "$src" |
    magick - -background none -gravity center -extent "$1x$2" "PNG32:$out/$4"
}

icon 44 Square44x44Logo.png
icon 44 Square44x44Logo.scale-100.png
icon 88 Square44x44Logo.scale-200.png
for n in 16 24 32 48 256; do
  icon "$n" "Square44x44Logo.targetsize-$n.png"
  icon "$n" "Square44x44Logo.targetsize-${n}_altform-unplated.png"
done

# Tiles: the icon takes about two thirds of the tile's height, as the Start tile templates do.
tile 150 150 100 Square150x150Logo.png
tile 150 150 100 Square150x150Logo.scale-100.png
tile 300 300 200 Square150x150Logo.scale-200.png
tile 310 150 100 Wide310x150Logo.png
tile 310 150 100 Wide310x150Logo.scale-100.png
tile 620 300 200 Wide310x150Logo.scale-200.png

icon 50 StoreLogo.png
icon 50 StoreLogo.scale-100.png
icon 100 StoreLogo.scale-200.png

echo "wrote $(cd "$out" && pwd)"
