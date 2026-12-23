#!/bin/sh
# make_hero.sh <window capture.png> <out.png> [gradient from] [gradient to]
# Puts a window capture with a soft shadow on a rounded gradient card. The capture itself is not scaled.
set -eu
shot=$1
out=$2
from=${3:-#b9d95a}
to=${4:-#3f5a22}
W=1840
H=1180
R=40
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

magick -size ${W}x${H} -define gradient:angle=135 "gradient:${from}-${to}" "$tmp/bg.png"
magick "$tmp/bg.png" \( -size 1500x1500 radial-gradient:'#ffffff40-#ffffff00' \) \
  -gravity NorthWest -geometry -450-650 -composite "$tmp/bg2.png"
magick "$shot" \( +clone -background black -shadow 60x30+0+26 \) +swap -background none -layers merge +repage "$tmp/win.png"
magick "$tmp/bg2.png" "$tmp/win.png" -gravity Center -geometry +0+14 -composite "$tmp/comp.png"
magick "$tmp/comp.png" \( -size ${W}x${H} xc:none -fill white -draw "roundrectangle 0,0,$((W - 1)),$((H - 1)),$R,$R" \) \
  -alpha set -compose DstIn -composite -strip -depth 8 -define png:compression-level=9 "$out"
