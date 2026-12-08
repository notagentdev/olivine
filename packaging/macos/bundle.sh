#!/bin/sh
# Makes target/debug/Olivin.app out of the development build: the program, the
# plist and the icon of the bundle. Run it from anywhere; it needs no arguments.
set -eu

cd "$(dirname "$0")/../.."
cargo build -p olivin

app=target/debug/Olivin.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

cp target/debug/olivin "$app/Contents/MacOS/olivin"
cp packaging/macos/Info.plist "$app/Contents/Info.plist"
cp assets/app-icon/Olivin.icns "$app/Contents/Resources/Olivin.icns"

echo "made $app"
