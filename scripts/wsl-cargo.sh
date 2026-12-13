#!/bin/bash
# Run cargo inside WSL with the target dir on the Linux filesystem (fast I/O).
# The WSL machine has about 3.8 GB of RAM, so the job count is kept low.
source ~/.cargo/env
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR=$HOME/.cache/datum-target
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
exec cargo "$@"
