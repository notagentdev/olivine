#!/bin/sh
# Builds one app icon set from one square artwork.
# usage: make_iconset.sh <artwork.png> <set directory>
# Result in the set directory: master.png (1024), Olivin.iconset/ (macOS), Olivin.icns, olivin.ico (Windows),
# png/ (Linux sizes).
set -eu
art=$1
out=$2
mkdir -p "$out/Olivin.iconset" "$out/png"

# The macOS icon shape: the artwork as a rounded square of 824 x 824 (corner radius 185) in the middle of a
# transparent 1024 x 1024 canvas, with a soft shadow below it.
magick "$art" -alpha off -resize '824x824^' -gravity center -extent 824x824 \
  \( -size 824x824 xc:none -fill white -draw 'roundrectangle 0,0 823,823 185,185' \) \
  -alpha set -compose DstIn -composite "$out/tile.png"
magick -size 1024x1024 xc:none \
  \( "$out/tile.png" -background black -shadow '35x12+0+10' \) -gravity center -compose Over -composite \
  "$out/tile.png" -gravity center -compose Over -composite \
  "$out/master.png"
rm "$out/tile.png"

size() { magick "$out/master.png" -resize "$1x$1" "$2"; }
size 16   "$out/Olivin.iconset/icon_16x16.png"
size 32   "$out/Olivin.iconset/icon_16x16@2x.png"
size 32   "$out/Olivin.iconset/icon_32x32.png"
size 64   "$out/Olivin.iconset/icon_32x32@2x.png"
size 128  "$out/Olivin.iconset/icon_128x128.png"
size 256  "$out/Olivin.iconset/icon_128x128@2x.png"
size 256  "$out/Olivin.iconset/icon_256x256.png"
size 512  "$out/Olivin.iconset/icon_256x256@2x.png"
size 512  "$out/Olivin.iconset/icon_512x512.png"
size 1024 "$out/Olivin.iconset/icon_512x512@2x.png"
iconutil -c icns "$out/Olivin.iconset" -o "$out/Olivin.icns"
magick "$out/master.png" -define icon:auto-resize=256,64,48,32,24,16 "$out/olivin.ico"
for s in 16 24 32 48 64 128 256 512; do size "$s" "$out/png/olivin-$s.png"; done
echo "built $out: $(ls "$out/Olivin.iconset" | wc -l | tr -d ' ') iconset files, icns, ico, $(ls "$out/png" | wc -l | tr -d ' ') png"
