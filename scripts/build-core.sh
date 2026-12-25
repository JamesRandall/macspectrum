#!/bin/sh
# Builds the Rust core as build/lib/libsinclair.a (and macspectrum-cli).
#   scripts/build-core.sh              this Mac's architecture
#   PROFILE=quick scripts/build-core.sh  the same, in seconds, and a little slower to run
#   UNIVERSAL=1 scripts/build-core.sh  Apple silicon and Intel
set -e
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=26.0
mkdir -p build/lib build/bin
if [ -n "$UNIVERSAL" ]; then
    if command -v rustup > /dev/null; then
        for t in aarch64-apple-darwin x86_64-apple-darwin; do
            rustup target list --installed | grep -q $t || { echo "build-core: first, rustup target add $t" >&2; exit 1; }
        done
    fi
    for t in aarch64-apple-darwin x86_64-apple-darwin; do cargo build --release --target $t -p sinclair-ffi -p macspectrum-cli; done
    lipo -create target/aarch64-apple-darwin/release/libsinclair.a target/x86_64-apple-darwin/release/libsinclair.a -output build/lib/libsinclair.new
    lipo -create target/aarch64-apple-darwin/release/macspectrum-cli target/x86_64-apple-darwin/release/macspectrum-cli -output build/bin/macspectrum-cli
else
    PROFILE=${PROFILE:-release}
    cargo build --profile "$PROFILE" -p sinclair-ffi -p macspectrum-cli
    cp "target/$PROFILE/libsinclair.a" build/lib/libsinclair.new
    cp "target/$PROFILE/macspectrum-cli" build/bin/
fi
# SwiftPM doesn't notice when a library it links changes, so make it link again.
if cmp -s build/lib/libsinclair.new build/lib/libsinclair.a; then
    rm build/lib/libsinclair.new
else
    mv build/lib/libsinclair.new build/lib/libsinclair.a
    rm -f .build/out/Products/*/MacSpectrum .build/out/Products/*/macspectrum-mcp .build/out/Products/*/MacSpectrumQuickLook
    rm -rf .build/out/Products/*/*.xctest
fi
