#!/usr/bin/env bash
# Builds the Rust core for the browser: web/src/worker/engine.wasm.
#
# SQLite is C, so this needs wasi-sdk (https://github.com/WebAssembly/wasi-sdk)
# as well as the Rust target. WASI_SDK_PATH names it; without one, the pinned
# release is fetched once into ~/.cache/wasi-sdk.
set -euo pipefail
cd "$(dirname "$0")"

version=25
if [ -z "${WASI_SDK_PATH:-}" ]; then
  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) host=x86_64-linux ;;
    Linux-aarch64) host=arm64-linux ;;
    Darwin-arm64) host=arm64-macos ;;
    Darwin-x86_64) host=x86_64-macos ;;
    *) echo "No wasi-sdk build for this machine: set WASI_SDK_PATH." >&2; exit 1 ;;
  esac
  WASI_SDK_PATH="$HOME/.cache/wasi-sdk/wasi-sdk-$version.0-$host"
  if [ ! -x "$WASI_SDK_PATH/bin/clang" ]; then
    mkdir -p "$(dirname "$WASI_SDK_PATH")"
    curl -fsSL "https://github.com/WebAssembly/wasi-sdk/releases/download/wasi-sdk-$version/wasi-sdk-$version.0-$host.tar.gz" \
      | tar xz -C "$(dirname "$WASI_SDK_PATH")"
  fi
fi

export CC_wasm32_wasip1="$WASI_SDK_PATH/bin/clang"
export AR_wasm32_wasip1="$WASI_SDK_PATH/bin/llvm-ar"
export CFLAGS_wasm32_wasip1="--sysroot=$WASI_SDK_PATH/share/wasi-sysroot -D_WASI_EMULATED_PTHREAD"
# One thread, no shared libraries to load, and temporary tables in memory:
# the only files are the database and its journal (src/worker/files.ts).
export LIBSQLITE3_FLAGS="-DSQLITE_MAX_WORKER_THREADS=0 -USQLITE_ENABLE_LOAD_EXTENSION -DSQLITE_OMIT_LOAD_EXTENSION -USQLITE_ENABLE_API_ARMOR -DSQLITE_TEMP_STORE=3"

cargo build --release --locked --target wasm32-wasip1 --manifest-path engine/Cargo.toml
cp engine/target/wasm32-wasip1/release/takt_web_engine.wasm src/worker/engine.wasm
ls -lh src/worker/engine.wasm | awk '{print "web/src/worker/engine.wasm", $5}'
