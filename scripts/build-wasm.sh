#!/bin/bash
# Compile the engine to WebAssembly (run inside WSL/Linux).
#   pkg (JS glue + .d.ts) -> apps/web/src/wasm/pkg
#   .wasm binary          -> apps/web/public/wasm (served as a static file)
# Pass --dev for a fast unoptimised build.
set -e
source ~/.cargo/env 2>/dev/null || true
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$HOME/.cache/datum-target}
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
MODE=--release
if [ "$1" = "--dev" ]; then MODE=--dev; fi
wasm-pack build crates/datum-wasm --target web $MODE --out-dir ../../apps/web/src/wasm/pkg --out-name datum_wasm --no-pack
mkdir -p apps/web/public/wasm
cp apps/web/src/wasm/pkg/datum_wasm_bg.wasm apps/web/public/wasm/datum_wasm_bg.wasm
rm -f apps/web/src/wasm/pkg/.gitignore
ls -la apps/web/public/wasm
