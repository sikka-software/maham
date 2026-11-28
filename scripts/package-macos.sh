#!/usr/bin/env bash
# Builds the macOS release artifacts: a universal .app bundle and a .dmg.
# Must run on macOS. For signing, see docs/releasing.md.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# Keep local build paths out of the shipped binary.
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }--remap-path-prefix=$HOME=/home/user --remap-path-prefix=$ROOT=/maham"

VERSION="$(grep -m1 -E '^version = "' Cargo.toml | sed -E 's/^version = "([^"]+)".*/\1/')"
if [[ -z "$VERSION" ]]; then
    echo "Could not determine the workspace version from Cargo.toml" >&2
    exit 1
fi

echo "Building Maham $VERSION for macOS (universal)..."
rustup target add aarch64-apple-darwin x86_64-apple-darwin

cargo build --release -p maham-desktop --target aarch64-apple-darwin
cargo build --release -p maham-desktop --target x86_64-apple-darwin

UNIVERSAL_DIR="target/universal-apple-darwin/release"
mkdir -p "$UNIVERSAL_DIR"
lipo -create \
    -output "$UNIVERSAL_DIR/maham" \
    target/aarch64-apple-darwin/release/maham \
    target/x86_64-apple-darwin/release/maham

DIST="$ROOT/dist"
mkdir -p "$DIST"

(
    cd apps/desktop
    cargo packager --release --formats app,dmg --target universal-apple-darwin --out-dir "$DIST"
)

if [[ -d "$DIST/Maham.app" ]]; then
    ditto -c -k --sequesterRsrc --keepParent \
        "$DIST/Maham.app" \
        "$DIST/maham-$VERSION-macos-universal.zip"
fi

rm -rf "$DIST/.cargo-packager"

echo ""
echo "Artifacts in dist:"
ls -lh "$DIST"
