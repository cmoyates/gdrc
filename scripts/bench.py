#!/usr/bin/env python3
"""Save and compare divan benchmark runs.

    scripts/bench.py run <label> [-- <cargo bench args>]   run `cargo bench`, save medians
    scripts/bench.py compare <base> <candidate> [--threshold 5]

Runs are saved to target/bench/<label>.json (median nanoseconds per benchmark, keyed by
"bench/name/arg") with the raw output beside it. `compare` prints each benchmark's change and the
geometric mean of the candidate/base ratios; changes within the threshold (percent) count as noise.
Exit status of `compare` is 1 if any benchmark regressed beyond the threshold.
"""

import argparse
import json
import math
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "target" / "bench"
UNITS = {"ns": 1.0, "µs": 1e3, "us": 1e3, "ms": 1e6, "s": 1e9}
TIME = re.compile(r"^\s*([0-9.]+)\s*(ns|µs|us|ms|s)\s*$")
TREE_CHARS = "│├╰─ "


def parse(output: str) -> dict[str, float]:
    """Medians (ns) from divan's table output.

    Columns are fixed-width and aligned to the header's `│` separators; the tree drawing in the
    name column also uses `│`, so rows are cut at the header's separator positions.
    """
    medians: dict[str, float] = {}
    bench = None
    separators: list[int] = []
    stack: list[tuple[int, str]] = []
    for line in output.splitlines():
        if "fastest" in line and "median" in line and "│" in line:
            bench = line.split()[0]
            separators = [i for i, char in enumerate(line) if char == "│"]
            stack = []
            continue
        if bench is None or len(separators) < 2 or len(line) <= separators[1]:
            continue
        name_column = line[: separators[0]]
        stripped = name_column.lstrip(TREE_CHARS)
        if not stripped.strip():
            continue  # a throughput row
        depth = len(name_column) - len(stripped)
        name = stripped.split()[0]
        if not any(char.isalnum() for char in name):
            continue
        while stack and stack[-1][0] >= depth:
            stack.pop()
        stack.append((depth, name))
        median = TIME.match(line[separators[1] + 1 : separators[2] if len(separators) > 2 else None])
        if median:
            path = "/".join([bench] + [n for _, n in stack])
            medians[path] = float(median.group(1)) * UNITS[median.group(2)]
    return medians


def run(label: str, cargo_args: list[str]) -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    command = ["cargo", "bench", *cargo_args]
    print("$", " ".join(command), file=sys.stderr)
    result = subprocess.run(command, cwd=ROOT, capture_output=True, text=True)
    (OUT / f"{label}.txt").write_text(result.stdout + result.stderr)
    if result.returncode != 0:
        sys.stderr.write(result.stderr[-4000:])
        sys.exit(result.returncode)
    medians = parse(result.stdout)
    if not medians:
        sys.exit("no benchmark results parsed")
    (OUT / f"{label}.json").write_text(json.dumps(medians, indent=1, sort_keys=True))
    print(f"saved {len(medians)} medians to {OUT / (label + '.json')}")


def format_ns(ns: float) -> str:
    for unit, scale in (("s", 1e9), ("ms", 1e6), ("µs", 1e3)):
        if ns >= scale:
            return f"{ns / scale:.3g} {unit}"
    return f"{ns:.3g} ns"


def compare(base_label: str, candidate_label: str, threshold: float) -> int:
    base = json.loads((OUT / f"{base_label}.json").read_text())
    candidate = json.loads((OUT / f"{candidate_label}.json").read_text())
    shared = sorted(set(base) & set(candidate))
    if not shared:
        sys.exit("no benchmarks in common")
    width = max(len(name) for name in shared)
    regressions = 0
    log_sum = 0.0
    for name in shared:
        ratio = candidate[name] / base[name]
        log_sum += math.log(ratio)
        change = (ratio - 1) * 100
        verdict = ""
        if change > threshold:
            verdict = "  REGRESSED"
            regressions += 1
        elif change < -threshold:
            verdict = "  improved"
        print(
            f"{name:<{width}}  {format_ns(base[name]):>10} -> {format_ns(candidate[name]):>10}"
            f"  {change:+7.1f}%{verdict}"
        )
    geomean = math.exp(log_sum / len(shared))
    print(f"\ngeometric mean ratio: {geomean:.4f} ({(geomean - 1) * 100:+.1f}%) over {len(shared)}")
    for name in sorted(set(base) ^ set(candidate)):
        print(f"only in one run: {name}")
    return 1 if regressions else 0


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    run_parser = sub.add_parser("run")
    run_parser.add_argument("label")
    run_parser.add_argument("cargo_args", nargs=argparse.REMAINDER)
    compare_parser = sub.add_parser("compare")
    compare_parser.add_argument("base")
    compare_parser.add_argument("candidate")
    compare_parser.add_argument("--threshold", type=float, default=5.0)
    args = parser.parse_args()
    if args.command == "run":
        cargo_args = args.cargo_args[1:] if args.cargo_args[:1] == ["--"] else args.cargo_args
        run(args.label, cargo_args)
    else:
        sys.exit(compare(args.base, args.candidate, args.threshold))


if __name__ == "__main__":
    main()
