#!/usr/bin/env bash
set -euo pipefail

# Builds MapLibre Native's core, which draws the Places map in the Mac app,
# as one static library for the architectures asked for:
#
#   scripts/build_maplibre_core.sh                  # this Mac's own
#   scripts/build_maplibre_core.sh arm64 x86_64     # both, for a release
#
# It leaves build/maplibre/libtakt-maplibre-core.a and headers.tar.gz, which
# .cargo/config.toml points the `maplibre_native` crate at. An architecture
# already built is kept, so only the first run is slow.
#
# From source, for both, because upstream's ready-made library is for Apple
# silicon alone, and is a debug build on libuv's run loop where the crate
# expects macOS's own. This one needs nothing that isn't part of macOS. Building needs Xcode, CMake and
# Ninja (`brew install cmake ninja`).

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
# The commit the crate in desktop/Cargo.toml was written against: `MLN_COMMIT`
# in its build.rs. They change together.
COMMIT="a33d3f00fb9dbf9117ce18edd799aa0ca5bcce5b"
# Raise this when the build below changes, so what was built before isn't kept.
RECIPE=2
DEPLOYMENT_TARGET="14.3"

OUT="$ROOT_DIR/build/maplibre"
SOURCE="$OUT/maplibre-native"
KEPT="$OUT/$COMMIT-$RECIPE"

if [[ $# -gt 0 ]]; then ARCHS=("$@"); else ARCHS=("$(uname -m)"); fi
for arch in "${ARCHS[@]}"; do
  case "$arch" in
    arm64 | x86_64) ;;
    *) echo "error: no such Mac architecture: $arch" >&2; exit 1 ;;
  esac
done

fetch_source() {
  if [[ "$(git -C "$SOURCE" rev-parse HEAD 2>/dev/null)" != "$COMMIT" ]]; then
    rm -rf "$SOURCE"
    git init --quiet "$SOURCE"
    git -C "$SOURCE" remote add origin https://github.com/maplibre/maplibre-native.git
    git -C "$SOURCE" fetch --quiet --depth 1 origin "$COMMIT"
    git -C "$SOURCE" checkout --quiet FETCH_HEAD
  fi
  # Without this patch the map is blank on a real Intel Mac, though not under
  # Rosetta: the picture is never fetched from the graphics card's memory.
  git -C "$SOURCE" checkout --quiet --force HEAD
  git -C "$SOURCE" apply "$ROOT_DIR/scripts/maplibre_core.patch"
  git -C "$SOURCE" submodule update --quiet --init --recursive --depth 1
}

build() {
  local arch="$1" tree="$OUT/tree-$1"
  for tool in cmake ninja; do
    if ! command -v "$tool" >/dev/null; then
      echo "error: $tool is needed to build the map (brew install cmake ninja)" >&2
      exit 1
    fi
  done
  fetch_source
  echo "==> Building MapLibre Native for ${arch}…"
  rm -rf "$tree"
  # COMPILER_SUPPORTS_MARCH_NATIVE: vendor/fsst would otherwise build for the
  # processor of the machine building it, not the one running it.
  cmake -S "$SOURCE" -B "$tree" -G Ninja \
    -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_OSX_ARCHITECTURES="$arch" \
    -DCMAKE_OSX_DEPLOYMENT_TARGET="$DEPLOYMENT_TARGET" \
    -DCOMPILER_SUPPORTS_MARCH_NATIVE=OFF \
    -DMLN_WITH_METAL=ON \
    -DMLN_WITH_GLFW=OFF \
    -DMLN_WITH_WERROR=OFF \
    -DMLN_DARWIN_USE_LIBUV=OFF \
    -DMLN_CREATE_AUTORELEASEPOOL=ON
  if grep -q -e '-march=native' "$tree/build.ninja"; then
    echo "error: MapLibre would be built for this machine's processor only" >&2
    exit 1
  fi
  cmake --build "$tree" --target mbgl-core
  # The core and the libraries it was built with, as one. ICU, FreeType,
  # HarfBuzz and the rest are its own copies; what is left is macOS's.
  local parts=() name found
  for name in mbgl-core mbgl-freetype mbgl-harfbuzz mbgl-vendor-csscolorparser \
    mbgl-vendor-parsedate mbgl-vendor-icu mlt-cpp fastpfor-lib; do
    found="$(find "$tree" -name "lib$name.a" | head -1)"
    if [[ -z "$found" ]]; then
      echo "error: MapLibre's build made no lib$name.a" >&2
      exit 1
    fi
    parts+=("$found")
  done
  mkdir -p "$KEPT"
  xcrun libtool -static -no_warning_for_no_symbols -o "$KEPT/$arch.part" "${parts[@]}"
  mv "$KEPT/$arch.part" "$KEPT/$arch.a"
  tar czf "$KEPT/headers.tar.gz" -C "$SOURCE" \
    include \
    platform/default/include \
    vendor/maplibre-native-base/include \
    vendor/maplibre-native-base/deps/variant/include \
    vendor/maplibre-native-base/deps/geometry.hpp/include \
    vendor/maplibre-native-base/deps/geojson.hpp/include \
    vendor/metal-cpp \
    vendor/expected-lite/include
  rm -rf "$tree"
}

slices=()
for arch in "${ARCHS[@]}"; do
  [[ -f "$KEPT/$arch.a" ]] || build "$arch"
  slices+=("$KEPT/$arch.a")
done

# Written only when it differs: the crate is built again whenever it changes.
place() {
  cmp -s "$1" "$2" || cp "$1" "$2"
}
xcrun lipo -create "${slices[@]}" -output "$KEPT/all.a"
place "$KEPT/all.a" "$OUT/libtakt-maplibre-core.a"
place "$KEPT/headers.tar.gz" "$OUT/headers.tar.gz"
rm -f "$KEPT/all.a"
echo "MapLibre Native: $(xcrun lipo -archs "$OUT/libtakt-maplibre-core.a")"
