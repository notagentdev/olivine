#!/bin/sh
# Installs the desktop entry and the icons of Olivine for the current user, so
# that the app and its window carry the icon, and copies the skill of the agents
# into the folders of the agent programs that are on this machine. The program
# itself has to be on the PATH already: see packaging/README.md.
set -eu

cd "$(dirname "$0")/../.."
data="${XDG_DATA_HOME:-$HOME/.local/share}"
icons="$data/icons/hicolor"

for size in 16 24 32 48 64 128 256 512; do
    mkdir -p "$icons/${size}x${size}/apps"
    cp "assets/app-icon/png/olivin-$size.png" "$icons/${size}x${size}/apps/olivin.png"
done

mkdir -p "$data/applications"
cp packaging/linux/olivin.desktop "$data/applications/olivin.desktop"

echo "installed the icons in $icons and the entry in $data/applications"

for root in "$HOME/.claude" "$HOME/.codex" "$HOME/.agents"; do
    [ -d "$root" ] || continue
    rm -rf "$root/skills/olivine"
    mkdir -p "$root/skills"
    cp -R skills/olivine "$root/skills/olivine"
    echo "copied the skill to $root/skills/olivine"
done
