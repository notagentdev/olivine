#!/bin/sh
# Installs Olivine for the current user: makes the bundle, puts it in /Applications, tells Launch
# Services about it, links olivin-cli into ~/.local/bin and copies the skill of the agents into the
# folders of the agent programs that are on this machine. Run it from anywhere; it needs no arguments.
set -eu

cd "$(dirname "$0")/../.."
packaging/macos/bundle.sh

app=/Applications/Olivine.app
rm -rf "$app"
ditto target/debug/Olivine.app "$app"
echo "installed $app"

lsregister=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
"$lsregister" -f "$app"
echo "registered $app with Launch Services"

mkdir -p "$HOME/.local/bin"
ln -sf "$app/Contents/MacOS/olivin-cli" "$HOME/.local/bin/olivin-cli"
echo "linked $HOME/.local/bin/olivin-cli to the program in the bundle"

for root in "$HOME/.claude" "$HOME/.codex" "$HOME/.agents"; do
    [ -d "$root" ] || continue
    rm -rf "$root/skills/olivine"
    mkdir -p "$root/skills"
    cp -R skills/olivine "$root/skills/olivine"
    echo "copied the skill to $root/skills/olivine"
done

case ":$PATH:" in
    *":$HOME/.local/bin:"*) ;;
    *) echo "warning: $HOME/.local/bin is not on the PATH, so olivin-cli is not found by name" >&2 ;;
esac
