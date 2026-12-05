#!/bin/sh
# Runs the whole test suite and fails when it takes longer than the budget
# (compilation excluded: it is done first). Budget: 60 s, always.
set -eu
BUDGET="${TEST_BUDGET_SECONDS:-60}"
cargo test --workspace --all-targets --no-run --quiet
start=$(date +%s)
cargo test --workspace --all-targets --quiet
elapsed=$(( $(date +%s) - start ))
echo "tests ran in ${elapsed}s (budget ${BUDGET}s)"
if [ "$elapsed" -gt "$BUDGET" ]; then
  echo "test budget exceeded: ${elapsed}s > ${BUDGET}s" >&2
  exit 1
fi
