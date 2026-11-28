#!/usr/bin/env bash
# Builds the Linux release artifacts: a Debian package and a portable tarball.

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

echo "Building Maham $VERSION for Linux..."
cargo build --release -p maham-desktop

DIST="$ROOT/dist"
mkdir -p "$DIST"

(
    cd apps/desktop
    cargo packager --release --formats deb --out-dir "$DIST"
)

STAGE="$DIST/maham-$VERSION-linux-x86_64"
rm -rf "$STAGE"
mkdir -p "$STAGE"
cp target/release/maham "$STAGE/"
cp LICENSE README.md "$STAGE/"

tar -czf "$DIST/maham-$VERSION-linux-x86_64.tar.gz" -C "$STAGE" .
rm -rf "$STAGE"
rm -rf "$DIST/.cargo-packager"

echo ""
echo "Artifacts in dist:"
ls -lh "$DIST"
