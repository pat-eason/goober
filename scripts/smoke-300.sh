#!/usr/bin/env bash
# The engine with 300 terminals, 10 of them streaming, started with the 256
# descriptors that macOS gives a process.
#
#   scripts/smoke-300.sh           a minute. Fails when the engine takes more
#                                  memory than B1 in bench/RESULTS.md allows
#   scripts/smoke-300.sh --soak    8 hours. Fails when it grows by more than 5%
#                                  from the first hour to the last half hour
#
# Plug the computer in and leave it alone for the soak. The report goes to
# bench/results/. More options are in smoke-300.ts, such as --minutes 10.
# Everything runs in a temporary directory, whatever GOOBER_DATA_DIR says.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --quiet --release -p goober-engine -p loadgen
unset GOOBER_DATA_DIR
# Awake for as long as the run takes, on battery as well.
exec caffeinate -i -s node scripts/smoke-300.ts "$@"
