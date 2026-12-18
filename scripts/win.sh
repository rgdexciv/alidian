#!/bin/bash
# Windows side (Git Bash): run the WSL scripts without typing the /mnt path.
#   scripts/win.sh cargo test -p alidian-core
#   scripts/win.sh wasm [--dev]
#   scripts/win.sh mcp [folder]
set -eo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd -W | sed -E 's#^([A-Za-z]):#/mnt/\L\1#')
DISTRO=${ALIDIAN_WSL_DISTRO:-kali-linux}
case "$1" in
  cargo) shift; MSYS_NO_PATHCONV=1 wsl.exe -d "$DISTRO" -- bash "$ROOT/scripts/wsl-cargo.sh" "$@" 2>&1 | tr -d '\0' ;;
  wasm) shift; MSYS_NO_PATHCONV=1 wsl.exe -d "$DISTRO" -- bash "$ROOT/scripts/build-wasm.sh" "$@" 2>&1 | tr -d '\0' ;;
  mcp) shift; MSYS_NO_PATHCONV=1 wsl.exe -d "$DISTRO" -- bash "$ROOT/scripts/build-mcp.sh" "$@" 2>&1 | tr -d '\0' ;;
  *) echo "usage: scripts/win.sh cargo <args> | wasm [--dev] | mcp [folder]" >&2; exit 2 ;;
esac
