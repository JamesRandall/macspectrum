#!/bin/sh
# Builds build/MacSpectrum.app.
#
#   scripts/build-app.sh                  ad-hoc signed, this Mac's architecture
#   DEV=1 scripts/build-app.sh            for working on it: builds in seconds, runs a little slower
#   UNIVERSAL=1 SIGN_IDENTITY="Developer ID Application: ..." scripts/build-app.sh
#
# With a signing identity, everything's signed for notarisation: hardened
# runtime and secure timestamps, inside out (scripts/release.sh does this).
# The app carries macspectrum-mcp, macspectrum-cli and the Quick Look extension, so an installed copy works
# with `claude mcp add macspectrum -- /Applications/MacSpectrum.app/Contents/MacOS/macspectrum-mcp --attach`.
set -e
cd "$(dirname "$0")/.."

CONFIG=release
if [ -n "$DEV" ]; then
    CONFIG=debug
    export PROFILE=quick
fi
scripts/build-core.sh
if [ -n "$UNIVERSAL" ]; then
    ARCHS="--arch arm64 --arch x86_64"
fi
swift build -c $CONFIG $ARCHS
BIN=$(swift build -c $CONFIG $ARCHS --show-bin-path)

APP=build/MacSpectrum.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$APP/Contents/Frameworks"
cp "$BIN/MacSpectrum" "$BIN/macspectrum-mcp" build/bin/macspectrum-cli "$APP/Contents/MacOS/"
cp Apps/MacSpectrum/Info.plist "$APP/Contents/Info.plist"
# The icon's layers are drawn by Tools/icon/draw.swift. (Absolute paths:
# actool hands the work to a helper that resolves others from elsewhere.)
if ! xcrun actool "$PWD/Apps/MacSpectrum/Resources/AppIcon.icon" --compile "$PWD/$APP/Contents/Resources" --platform macosx \
    --minimum-deployment-target 26.0 --app-icon AppIcon \
    --output-partial-info-plist "$PWD/build/AppIcon-partial.plist" > build/actool.log 2>&1 || [ ! -f "$APP/Contents/Resources/Assets.car" ]; then
    # (It needs Xcode's first launch to have been finished: xcodebuild -runFirstLaunch.)
    echo "actool isn't working (see build/actool.log), so the icon's a plain one."
    swiftc Tools/icon/draw.swift -o build/draw-icon && build/draw-icon build/AppIcon.iconset
    iconutil -c icns build/AppIcon.iconset -o "$APP/Contents/Resources/AppIcon.icns"
fi
rm -f build/AppIcon-partial.plist
cp WHATSNEW.md "$APP/Contents/Resources/WhatsNew.md"
ditto resources/roms "$APP/Contents/Resources/roms"
ditto resources/programs "$APP/Contents/Resources/programs"
if [ -d docs/guides ]; then ditto docs/guides "$APP/Contents/Resources/guides"; fi
ditto Licences "$APP/Contents/Resources/Licences"
cp LICENSE "$APP/Contents/Resources/Licences/MacSpectrum.txt"
ditto "$BIN/Sparkle.framework" "$APP/Contents/Frameworks/Sparkle.framework"

# The Quick Look preview, for everything the app opens that isn't the system's own type.
APPEX="$APP/Contents/PlugIns/MacSpectrumQuickLook.appex"
mkdir -p "$APPEX/Contents/MacOS"
cp "$BIN/MacSpectrumQuickLook" "$APPEX/Contents/MacOS/"
cp Tools/quicklook/Info.plist "$APPEX/Contents/Info.plist"
plutil -replace NSExtension.NSExtensionAttributes.QLSupportedContentTypes -json "$(plutil -convert json -o - "$APP/Contents/Info.plist" | python3 -c '
import json, sys
print(json.dumps([t["UTTypeIdentifier"] for t in json.load(sys.stdin).get("UTImportedTypeDeclarations", [])]))')" "$APPEX/Contents/Info.plist"

set_plist() {
    [ -n "$2" ] || return 0
    plutil -replace "$1" -string "$2" "$APP/Contents/Info.plist"
    # (The extension's version is the app's.)
    case "$1" in CFBundle*) plutil -replace "$1" -string "$2" "$APPEX/Contents/Info.plist" ;; esac
}
set_plist SUPublicEDKey "$SPARKLE_PUBLIC_KEY"
set_plist SUFeedURL "$SPARKLE_FEED_URL"
set_plist CFBundleShortVersionString "$VERSION"
set_plist CFBundleVersion "$BUILD_NUMBER"

IDENTITY="${SIGN_IDENTITY:--}"
if [ "$IDENTITY" = "-" ]; then
    # Ad hoc: no hardened runtime, whose library validation would reject
    # the (also ad hoc, so "different team") Sparkle framework.
    OPTIONS="--timestamp=none"
else
    OPTIONS="--options runtime --timestamp"
fi
sign() { codesign --force $OPTIONS --sign "$IDENTITY" "$@" 2>&1 | grep -v "replacing existing signature" || true; }
# Sparkle's helpers first, then the framework, the tools and the app.
SPARKLE="$APP/Contents/Frameworks/Sparkle.framework/Versions/B"
sign "$SPARKLE/XPCServices/Installer.xpc"
sign --preserve-metadata=entitlements "$SPARKLE/XPCServices/Downloader.xpc"
sign "$SPARKLE/Autoupdate"
sign "$SPARKLE/Updater.app"
sign "$APP/Contents/Frameworks/Sparkle.framework"
sign "$APP/Contents/MacOS/macspectrum-mcp"
sign "$APP/Contents/MacOS/macspectrum-cli"
sign --entitlements Tools/quicklook/QuickLook.entitlements "$APPEX"
sign "$APP"
codesign --verify --deep --strict "$APP"
echo "Built $APP"
