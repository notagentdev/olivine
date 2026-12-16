#!/bin/sh
# Makes target/debug/Olivine.app out of the development build: the two programs
# (the app and its command line program), the plist, the icons of the bundle
# (Assets.car for macOS 26 and later, Olivin.icns before), the third-party notices
# and the skill of the agents. Run it from anywhere; it needs no arguments.
set -eu

cd "$(dirname "$0")/../.."
cargo build -p olivin -p olivin-cli

app=target/debug/Olivine.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

cp target/debug/olivin "$app/Contents/MacOS/olivin"
cp target/debug/olivin-cli "$app/Contents/MacOS/olivin-cli"
cp packaging/macos/Info.plist "$app/Contents/Info.plist"
cp assets/app-icon/Olivin.icns "$app/Contents/Resources/Olivin.icns"
cp assets/app-icon/Assets.car "$app/Contents/Resources/Assets.car"
cp packaging/THIRD-PARTY-NOTICES.md "$app/Contents/Resources/THIRD-PARTY-NOTICES.md"
mkdir -p "$app/Contents/Resources/skills"
cp -R skills/olivine "$app/Contents/Resources/skills/olivine"

echo "made $app"
