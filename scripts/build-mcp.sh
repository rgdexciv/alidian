#!/bin/bash
# Build datum-mcp for Windows (x86-64, cross-compiled with mingw-w64) and
# Linux (x86-64), with the small "mcp" profile, and copy both into a folder:
# apps/web/public/downloads unless another is given.
#   bash scripts/build-mcp.sh [folder]        (inside WSL)
#   bash scripts/win.sh mcp [folder]          (from Windows)
set -eo pipefail
source ~/.cargo/env
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR=$HOME/.cache/datum-target
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
# Paths of this computer (the home folder, with the user name in it, and the
# project folder) are written plainly as ~ and . in what is built, so the
# files the site serves carry none of them.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=~ --remap-path-prefix=$PWD=."
rustup target list --installed | grep -q '^x86_64-pc-windows-gnu$' || rustup target add x86_64-pc-windows-gnu
cargo build -q -p datum-mcp --profile mcp --target x86_64-pc-windows-gnu
cargo build -q -p datum-mcp --profile mcp
out=${1:-apps/web/public/downloads}
mkdir -p "$out"
cp "$CARGO_TARGET_DIR/x86_64-pc-windows-gnu/mcp/datum-mcp.exe" "$out/datum-mcp-windows-x64.exe"
cp "$CARGO_TARGET_DIR/mcp/datum-mcp" "$out/datum-mcp-linux-x64"
chmod +x "$out/datum-mcp-linux-x64"
for f in "$out/datum-mcp-windows-x64.exe" "$out/datum-mcp-linux-x64"; do
  if grep -a -q -e "$HOME" -e "$PWD" "$f"; then
    echo "build-mcp: $f still holds a path of this computer" >&2
    exit 1
  fi
done
ls -la "$out"
