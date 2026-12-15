#!/usr/bin/env python3
"""Summarize a results/*.jsonl file: median across runs, baseline vs fix."""
import json
import statistics
import sys
from collections import defaultdict


def main(path):
    runs = defaultdict(lambda: defaultdict(list))
    with open(path) as f:
        for line in f:
            r = json.loads(line)
            runs[(r["material"], r["materials"], r["changed"])][r["variant"]].append(r)

    print(f"\nresults: {path}")
    print("frame time in ms (median across runs); fps = 1000 / mean frame time\n")
    header = (
        f"{'scenario':<24} {'base median':>11} {'fix median':>10} "
        f"{'base fps':>9} {'fix fps':>8} {'fps gain':>9}"
    )
    print(header)
    print("-" * len(header))
    for (material, materials, changed), by_variant in sorted(runs.items()):
        if set(by_variant) != {"baseline", "fix"}:
            continue
        med = {v: statistics.median(r["median_ms"] for r in by_variant[v]) for v in by_variant}
        fps = {v: 1000 / statistics.median(r["mean_ms"] for r in by_variant[v]) for v in by_variant}
        label = f"{material} n={materials} chg={changed}"
        print(
            f"{label:<24} {med['baseline']:>11.3f} {med['fix']:>10.3f} "
            f"{fps['baseline']:>9.0f} {fps['fix']:>8.0f} {fps['fix'] / fps['baseline']:>8.2f}x"
        )


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("usage: summarize.py results/<file>.jsonl")
    main(sys.argv[1])
