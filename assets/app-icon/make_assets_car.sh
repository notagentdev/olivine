#!/bin/sh
# Compiles the macOS 26 app icon: Olivin.icon -> Assets.car, beside this script.
# Needs macOS and Xcode 26 or later (actool). macOS 26 draws an icon from a .icns that
# does not fill its own icon shape on a grey or white plate; the Assets.car icon does fill it.
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
xcrun actool Olivin.icon --compile "$out" --output-format human-readable-text --notices --warnings \
  --output-partial-info-plist "$out/partial.plist" --app-icon Olivin --include-all-app-icons \
  --enable-on-demand-resources NO --development-region en --target-device mac \
  --minimum-deployment-target 11.0 --platform macosx
cp "$out/Assets.car" Assets.car
echo "built $(pwd)/Assets.car"
