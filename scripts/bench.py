#!/usr/bin/env python3
"""Save and compare divan benchmark runs.

    scripts/bench.py run <label> [--repeat N] [--filter REGEX]
    scripts/bench.py compare <base> <candidate> [--threshold PERCENT]

`run` builds the benches once (`cargo bench --no-run`), then runs every benchmark function in its
own process (results otherwise depend on what ran earlier in the process, through allocator
state), `--repeat` times. `--filter` is a regex over "<bench file>::<function>", e.g.
"shapes::ellipsoid" or "^editor::". Saves target/bench/<label>.json: per benchmark path
("shapes/ellipsoid_filled/64") the median of the repeats' medians and every repeat's median, in ns.

`compare` prints each benchmark's change and the geometric mean of the candidate/base ratios. A
change counts only beyond its noise band: the larger of --threshold (default 3 %) and the spread
(max/min - 1) between repeats in either run. Exit status 1 if anything regressed beyond its band.
"""

import argparse
import json
import math
import re
import statistics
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
    name column also uses `│`, so rows are cut at the header's separator positions. Rows without a
    time in the median column (throughput, allocation counts) are skipped.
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
            continue
        name = stripped.split()[0]
        if name.endswith(":") or not any(char.isalnum() for char in name):
            continue
        depth = len(name_column) - len(stripped)
        while stack and stack[-1][0] >= depth:
            stack.pop()
        stack.append((depth, name))
        end = separators[2] if len(separators) > 2 else None
        median = TIME.match(line[separators[1] + 1 : end])
        if median:
            path = "/".join([bench] + [n for _, n in stack])
            medians[path] = float(median.group(1)) * UNITS[median.group(2)]
    return medians


def bench_binaries() -> dict[str, str]:
    """Builds the benches; returns {bench file: executable}."""
    result = subprocess.run(
        ["cargo", "bench", "--no-run", "--message-format=json"],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        sys.stderr.write(result.stderr[-4000:])
        sys.exit(result.returncode)
    binaries = {}
    for line in result.stdout.splitlines():
        message = json.loads(line)
        target = message.get("target", {})
        if (
            message.get("reason") == "compiler-artifact"
            and "bench" in target.get("kind", [])
            and message.get("executable")
        ):
            binaries[target["name"]] = message["executable"]
    return binaries


def functions(binary: str) -> list[str]:
    """Top-level benchmark functions, from `--list`."""
    listing = subprocess.run([binary, "--list"], capture_output=True, text=True).stdout
    return [line[3:].strip() for line in listing.splitlines() if line[:3] in ("├─ ", "╰─ ")]


def run(label: str, repeat: int, filter_regex: str | None) -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    pattern = re.compile(filter_regex) if filter_regex else None
    runs: dict[str, list[float]] = {}
    raw = []
    for bench, binary in sorted(bench_binaries().items()):
        for function in functions(binary):
            if pattern and not pattern.search(f"{bench}::{function}"):
                continue
            for _ in range(repeat):
                command = [binary, "--bench", f"^{bench}::{function}(::|$)"]
                result = subprocess.run(command, cwd=ROOT, capture_output=True, text=True)
                raw.append(result.stdout)
                if result.returncode != 0:
                    sys.stderr.write(result.stdout[-2000:] + result.stderr[-2000:])
                    sys.exit(f"benchmark failed: {bench}::{function}")
                for path, median in parse(result.stdout).items():
                    runs.setdefault(path, []).append(median)
            print(f"{bench}::{function}", file=sys.stderr)
    if not runs:
        sys.exit("no benchmark results")
    saved = {
        path: {"median": statistics.median(values), "runs": values}
        for path, values in sorted(runs.items())
    }
    (OUT / f"{label}.json").write_text(json.dumps(saved, indent=1))
    (OUT / f"{label}.txt").write_text("\n".join(raw))
    print(f"saved {len(saved)} benchmarks to {OUT / (label + '.json')}")


def format_ns(ns: float) -> str:
    for unit, scale in (("s", 1e9), ("ms", 1e6), ("µs", 1e3)):
        if ns >= scale:
            return f"{ns / scale:.3g} {unit}"
    return f"{ns:.3g} ns"


def spread(runs: list[float]) -> float:
    return max(runs) / min(runs) - 1 if len(runs) > 1 else 0.0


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
        before, after = base[name], candidate[name]
        ratio = after["median"] / before["median"]
        log_sum += math.log(ratio)
        change = (ratio - 1) * 100
        band = max(threshold, 100 * spread(before["runs"]), 100 * spread(after["runs"]))
        verdict = ""
        if change > band:
            verdict = "  REGRESSED"
            regressions += 1
        elif change < -band:
            verdict = "  improved"
        print(
            f"{name:<{width}}  {format_ns(before['median']):>9} -> {format_ns(after['median']):>9}"
            f"  {change:+7.1f}%  (noise ±{band:.1f}%){verdict}"
        )
    geomean = math.exp(log_sum / len(shared))
    print(f"\ngeometric mean ratio: {geomean:.4f} ({(geomean - 1) * 100:+.1f}%) over {len(shared)}")
    for name in sorted(set(base) ^ set(candidate)):
        print(f"only in one run: {name}")
    return 1 if regressions else 0


def main() -> None:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    sub = parser.add_subparsers(dest="command", required=True)
    run_parser = sub.add_parser("run")
    run_parser.add_argument("label")
    run_parser.add_argument("--repeat", type=int, default=1)
    run_parser.add_argument("--filter")
    compare_parser = sub.add_parser("compare")
    compare_parser.add_argument("base")
    compare_parser.add_argument("candidate")
    compare_parser.add_argument("--threshold", type=float, default=3.0)
    args = parser.parse_args()
    if args.command == "run":
        run(args.label, args.repeat, args.filter)
    else:
        sys.exit(compare(args.base, args.candidate, args.threshold))


if __name__ == "__main__":
    main()
