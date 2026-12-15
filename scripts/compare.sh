#!/usr/bin/env bash
# Run baseline and fix across scenarios, alternating variants to reduce drift,
# then print a comparison table.
#
# usage: scripts/compare.sh [REPEATS]   (default 3)
# env:   FRAMES, WARMUP, SCENARIOS ("material:materials:changed ...")
set -euo pipefail

cd "$(dirname "$0")/.."
REPEATS="${1:-3}"
FRAMES="${FRAMES:-500}"
WARMUP="${WARMUP:-200}"
SCENARIOS="${SCENARIOS:-storage:1000:100 storage:10000:0 storage:10000:100 storage:10000:1000 storage:10000:5000 control:10000:5000}"

cargo build --release -p bench-baseline -p bench-fix

mkdir -p results
OUT="results/$(date +%Y%m%d-%H%M%S).jsonl"

for scenario in $SCENARIOS; do
  IFS=: read -r material materials changed <<<"$scenario"
  for ((i = 1; i <= REPEATS; i++)); do
    for variant in baseline fix; do
      echo ">> $variant $scenario (run $i/$REPEATS)"
      "./target/release/bench-$variant" \
        --material "$material" --materials "$materials" --changed "$changed" \
        --warmup "$WARMUP" --frames "$FRAMES" --out "$OUT" 2>/dev/null | sed -n '/^\[/,$p'
    done
  done
done

python3 scripts/summarize.py "$OUT"
