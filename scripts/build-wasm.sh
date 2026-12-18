#!/bin/bash
# Compile the engine to WebAssembly (run inside WSL/Linux).
#   pkg (JS glue + .d.ts) -> apps/web/src/wasm/pkg
#   .wasm binary          -> apps/web/public/wasm (served as a static file)
# Pass --dev for a fast unoptimised build.
set -e
source ~/.cargo/env 2>/dev/null || true
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$HOME/.cache/alidian-target}
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
# Paths of this computer (the home folder, with the user name in it, and the
# project folder) are written plainly as ~ and . in what is built, so the
# files the site serves carry none of them.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=~ --remap-path-prefix=$PWD=."
MODE=--release
if [ "$1" = "--dev" ]; then MODE=--dev; fi
wasm-pack build crates/alidian-wasm --target web $MODE --out-dir ../../apps/web/src/wasm/pkg --out-name alidian_wasm --no-pack

# The glue calls WebGL methods such as gl.useProgram(). A dev-mode bundler takes
# any call shaped like x.useSomething() for a React hook and wraps the caller,
# which leaves the import undefined inside a worker. Writing the call as
# x["useSomething"]() is the same call, and the bundler leaves it alone.
GLUE=apps/web/src/wasm/pkg/alidian_wasm.js
sed -i -E 's/\.(use[A-Z][A-Za-z0-9]*)\(/["\1"](/g' "$GLUE"
if grep -qE '\.use[A-Z][A-Za-z0-9]*\(' "$GLUE"; then
  echo "build-wasm: the glue still has hook-shaped calls" >&2
  exit 1
fi

mkdir -p apps/web/public/wasm
cp apps/web/src/wasm/pkg/alidian_wasm_bg.wasm apps/web/public/wasm/alidian_wasm_bg.wasm
if grep -a -q -e "$HOME" -e "$PWD" apps/web/public/wasm/alidian_wasm_bg.wasm; then
  echo "build-wasm: the engine still holds a path of this computer" >&2
  exit 1
fi
rm -f apps/web/src/wasm/pkg/.gitignore
ls -la apps/web/public/wasm
