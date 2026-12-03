#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-${TMPDIR:-/tmp}/plain-writer-build}"
cargo build --release --locked
app="$PWD/output/typeit.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$CARGO_TARGET_DIR/release/typeit" "$app/Contents/MacOS/typeit.new"
# Replace the inode so an already-running editor keeps its executable intact.
mv "$app/Contents/MacOS/typeit.new" "$app/Contents/MacOS/typeit"
cp scripts/Info.plist "$app/Contents/Info.plist"
rsync -a --delete preview/ "$app/Contents/Resources/preview/"
icons="$(mktemp -d)/typeit.iconset"
mkdir -p "$icons"
trap 'rm -rf "$(dirname "$icons")"' EXIT
swift scripts/icon.swift "$icons"
iconutil -c icns "$icons" -o "$app/Contents/Resources/typeit.icns"
codesign --force --sign - "$app"
printf 'Built %s\n' "$app"
