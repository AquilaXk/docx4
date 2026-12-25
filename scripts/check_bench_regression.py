#!/usr/bin/env python3
"""Automated benchmark baseline & regression gate for docx4.

Pure Python 3 stdlib (zero external packages). Compares live `docx4 bench --json`
and optional `cargo bench --workspace` timings against `docs/bench-baseline.json`,
failing if any stage regresses beyond `--max-ratio` (default 3.0x to accommodate
shared CI runners while catching order-of-magnitude regressions).

Usage:
  python3 scripts/check_bench_regression.py --cli-bench ci_bench_out/bench.json --max-ratio 3.0
  python3 scripts/check_bench_regression.py --cli ./target/release/docx4 --baseline docs/bench-baseline.json --iterations 3
  python3 scripts/check_bench_regression.py --cli-bench ci_bench_out/bench.json --update
"""

from __future__ import annotations

import argparse
import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile
from typing import Dict

ROOT = pathlib.Path(__file__).resolve().parent.parent
BASELINE_PATH = ROOT / "docs" / "bench-baseline.json"

CLI_METRICS = ("open_us", "layout_avg_us", "query_us", "render_p1_us")
MICRO_RE = re.compile(
    r"^bench\s+([a-zA-Z0-9_]+)\s+\|\s+iters=\s*\d+\s+\|\s+median=\s*([0-9.]+)\s+us"
)


def parse_micro_bench_log(path: pathlib.Path) -> Dict[str, float]:
    out: Dict[str, float] = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        m = MICRO_RE.match(line.strip())
        if m:
            out[m.group(1)] = float(m.group(2))
    return out


def run_cli_bench(cli: str, iterations: int, dpi: int) -> Dict[str, float]:
    env = os.environ.copy()
    env.setdefault("DOCX4_FONT_DIR", str(ROOT / "assets" / "fonts"))
    with tempfile.TemporaryDirectory(prefix="docx4_bench_") as tmp:
        sample = pathlib.Path(tmp) / "sample.docx"
        subprocess.run([cli, "init-sample", "-o", str(sample)], check=True, env=env, stdout=subprocess.DEVNULL)
        proc = subprocess.run(
            [cli, "bench", str(sample), "--iterations", str(iterations), "--dpi", str(dpi), "--json"],
            check=True,
            env=env,
            capture_output=True,
            text=True,
        )
        return json.loads(proc.stdout)


def main() -> int:
    parser = argparse.ArgumentParser(description="Check docx4 benchmark timings against baseline.")
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--cli-bench", help="Path to JSON output from `docx4 bench --json`")
    group.add_argument("--cli", help="Path to `docx4` CLI binary to run `init-sample` + `bench --json` directly")
    parser.add_argument("--iterations", type=int, default=3, help="Iterations when running `--cli` directly (default: 3)")
    parser.add_argument("--dpi", type=int, default=150, help="Render DPI when running `--cli` directly (default: 150)")
    parser.add_argument("--micro-bench-log", default=None, help="Optional stdout log from `cargo bench -p docx4`")
    parser.add_argument("--baseline", default=str(BASELINE_PATH), help="Path to baseline JSON file")
    parser.add_argument("--max-ratio", type=float, default=3.0, help="Maximum allowed ratio current/baseline (default: 3.0)")
    parser.add_argument("--min-floor-us", type=float, default=1500.0, help="Minimum floor in us before ratio gating applies to single-shot CLI stages (avoids sub-ms OS scheduling jitter)")
    parser.add_argument("--update", action="store_true", help="Write current measurements as the new baseline JSON")
    args = parser.parse_args()

    if args.cli_bench:
        cli_data = json.loads(pathlib.Path(args.cli_bench).read_text(encoding="utf-8"))
    else:
        cli_data = run_cli_bench(args.cli, args.iterations, args.dpi)
    current_cli = {k: float(cli_data[k]) for k in CLI_METRICS}
    current_micro = parse_micro_bench_log(pathlib.Path(args.micro_bench_log)) if args.micro_bench_log else {}

    baseline_path = pathlib.Path(args.baseline)
    if args.update:
        payload = {
            "schema_version": 1,
            "default_max_ratio": args.max_ratio,
            "min_floor_us": args.min_floor_us,
            "cli_sample_bench_us": current_cli,
            "micro_bench_median_us": current_micro,
        }
        baseline_path.parent.mkdir(parents=True, exist_ok=True)
        baseline_path.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8", newline="\n")
        print(f"BENCH_BASELINE=UPDATED path={baseline_path}")
        return 0

    if not baseline_path.is_file():
        print(f"FAIL: missing benchmark baseline file {baseline_path}", file=sys.stderr)
        return 1

    baseline = json.loads(baseline_path.read_text(encoding="utf-8"))
    base_cli: Dict[str, float] = baseline.get("cli_sample_bench_us", {})
    base_micro: Dict[str, float] = baseline.get("micro_bench_median_us", {})

    failures = []
    print("| Metric | Baseline (us) | Current (us) | Limit (us) | Ratio | Status |")
    print("| :--- | ---: | ---: | ---: | ---: | :---: |")

    for key, cur_val in current_cli.items():
        if key not in base_cli:
            continue
        base_val = max(float(base_cli[key]), 1.0)
        limit = max(base_val * args.max_ratio, args.min_floor_us)
        ratio = cur_val / base_val
        ok = cur_val <= limit
        status = "PASS" if ok else "FAIL"
        print(f"| `cli.{key}` | {base_val:.1f} | {cur_val:.1f} | {limit:.1f} | {ratio:.2f}x | {status} |")
        if not ok:
            failures.append(f"cli.{key}: {cur_val:.1f} us > {limit:.1f} us (baseline {base_val:.1f} us * {args.max_ratio}x)")

    for key, cur_val in current_micro.items():
        if key not in base_micro:
            continue
        base_val = max(float(base_micro[key]), 0.5)
        limit = max(base_val * args.max_ratio, 100.0)
        ratio = cur_val / base_val
        ok = cur_val <= limit
        status = "PASS" if ok else "FAIL"
        print(f"| `micro.{key}` | {base_val:.2f} | {cur_val:.2f} | {limit:.2f} | {ratio:.2f}x | {status} |")
        if not ok:
            failures.append(f"micro.{key}: {cur_val:.2f} us > {limit:.2f} us (baseline {base_val:.2f} us * {args.max_ratio}x)")

    if failures:
        for f in failures:
            print(f"FAIL: {f}", file=sys.stderr)
        return 1

    print(f"BENCH_REGRESSION_GATE=PASS max_ratio={args.max_ratio}x checked_cli={len(current_cli)} checked_micro={len(current_micro)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
