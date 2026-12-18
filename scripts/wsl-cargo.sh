#!/bin/bash
# Run cargo inside WSL with the target dir on the Linux filesystem (fast I/O).
# The WSL machine has about 3.8 GB of RAM, so the job count is kept low.
source ~/.cargo/env
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR=$HOME/.cache/alidian-target
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
# Line tables only in debug builds: each test file is its own binary, and
# full debug info in every one filled the small disk; backtraces keep lines.
export CARGO_PROFILE_DEV_DEBUG=${CARGO_PROFILE_DEV_DEBUG:-line-tables-only}
exec cargo "$@"
