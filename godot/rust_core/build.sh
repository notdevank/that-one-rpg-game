#!/usr/bin/env bash
# Builds the godot_core GDExtension (WaterCore + WorldCore) and copies the shared
# library into godot/bin/. Also compiles the linked terrain_smooth / water_beds path deps.
# Usage: godot/rust_core/build.sh [debug|release]
#   debug   -> godot/bin/libgodot_core.so           (linux.debug.x86_64)
#   release -> godot/bin/libgodot_core.release.so   (linux.release.x86_64)
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROFILE="${1:-debug}"
if [ "$PROFILE" = "release" ]; then
  cargo build --manifest-path "$HERE/Cargo.toml" --release
  SRC="$HERE/target/release/libgodot_core.so"
  DST="$HERE/../bin/libgodot_core.release.so"
else
  cargo build --manifest-path "$HERE/Cargo.toml"
  SRC="$HERE/target/debug/libgodot_core.so"
  DST="$HERE/../bin/libgodot_core.so"
fi
mkdir -p "$HERE/../bin"
cp -f "$SRC" "$DST"
echo "copied $SRC -> $DST"
