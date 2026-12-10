#!/bin/sh
# Makes target/debug/Olivine.app out of the development build: the two programs
# (the app and its command line program), the plist, the icon of the bundle and
# the third-party notices. Run it from anywhere; it needs no arguments.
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
cp packaging/THIRD-PARTY-NOTICES.md "$app/Contents/Resources/THIRD-PARTY-NOTICES.md"

echo "made $app"
