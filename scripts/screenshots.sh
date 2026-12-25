#!/bin/sh
# Takes the README's pictures again, in docs/images.
#
# It needs build/MacSpectrum.app (scripts/build-app.sh), and leaves it alone:
# a copy of it runs a debug build, which has the code that sets the scenes
# (Services/Screenshots.swift). Its windows stay behind the desktop, it makes
# no sound, and its settings and files aren't yours. It takes a minute or two.
#
#   scripts/screenshots.sh [FOLDER]     the pictures as they were taken go here too
set -e
cd "$(dirname "$0")/.."
[ -d build/MacSpectrum.app ] || { echo "screenshots: first, scripts/build-app.sh" >&2; exit 1; }
swift build --product MacSpectrum

TEMP=$(mktemp -d)
trap 'rm -rf "$TEMP"' EXIT
ditto build/MacSpectrum.app "$TEMP/MacSpectrum.app"
cp "$(swift build --show-bin-path)/MacSpectrum" "$TEMP/MacSpectrum.app/Contents/MacOS/"
codesign --force --sign - "$TEMP/MacSpectrum.app"
SHOTS=${1:-$TEMP/shots}
mkdir -p "$SHOTS" docs/images
MACSPECTRUM_SCREENSHOTS=1 MACSPECTRUM_SELFTEST="$SHOTS" "$TEMP/MacSpectrum.app/Contents/MacOS/MacSpectrum"
for f in "$SHOTS"/*.png; do sips -Z 1280 "$f" --out docs/images/ > /dev/null; done
ls -l docs/images
