#!/usr/bin/env bash
set -euo pipefail

# Checks that a built Takt.app will open on any Mac it is meant for: both of
# its executables hold Apple silicon and Intel code, and neither needs a
# library that isn't part of macOS (one of Homebrew's would be there on the
# machine that built it and missing on the one that runs it).
#
#   scripts/check_desktop_bundle.sh build/desktop/Takt.app

APP="${1:?usage: check_desktop_bundle.sh <Takt.app>}"
failed=0
for file in "$APP/Contents/MacOS/Takt" "$APP/Contents/Helpers/takt"; do
  for arch in arm64 x86_64; do
    if ! lipo "$file" -verify_arch "$arch"; then
      echo "error: $file has no $arch code" >&2
      failed=1
      continue
    fi
    foreign="$(otool -arch "$arch" -L "$file" | tail -n +2 | awk '{print $1}' \
      | grep -v -e '^/usr/lib/' -e '^/System/Library/' || true)"
    if [[ -n "$foreign" ]]; then
      echo "error: $file ($arch) needs what macOS doesn't have:" $foreign >&2
      failed=1
    fi
  done
  echo "$file: $(lipo -archs "$file"), $(stat -f %z "$file") bytes"
done
exit "$failed"
