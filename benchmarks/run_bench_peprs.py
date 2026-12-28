"""Standalone peprs-only benchmark (peppy is never imported or run).

This is a self-contained companion to ``run_bench.py`` - it does NOT import or
modify it. It benchmarks only ``peprs``:

- initialization time (loading the project + applying sample modifiers)
- validation time against an eido schema (``peprs.eido``)
- peak memory footprint

The key difference from ``run_bench.py``: every single measurement runs in a
**fresh subprocess**, so the peak-RSS reading (``resource.getrusage``) is a clean
per-load footprint rather than a process-wide high-water mark polluted by earlier
loads/imports. That is why ``run_bench.py`` reported ~0 MB for peprs; here the
numbers are real.

Each (size, run) is repeated ``--runs`` times (default 3) and the **median**
across runs is taken per size (same methodology as the README).

Generate the PEPs first (or pass --generate):

    python bench/generate_peps.py

Then:

    python bench/run_bench_peprs.py                 # all sizes, 3 runs
    python bench/run_bench_peprs.py --sizes 100 1000
    python bench/run_bench_peprs.py --generate      # build missing PEPs first
    python bench/run_bench_peprs.py --no-validate   # init + memory only

Requires only ``peprs`` (plus ``peprs.eido`` for validation).
"""

from __future__ import annotations

import argparse
import csv
import json
import statistics
import subprocess
import sys
from pathlib import Path

BENCH_DIR = Path(__file__).resolve().parent
DEFAULT_PEPS_DIR = BENCH_DIR / "peps"
DEFAULT_SIZES = [5, 20, 100, 500, 1_000, 5_000, 10_000, 50_000, 100_000, 600_000, 1_000_000]
DEFAULT_RUNS = 3
DEFAULT_RAW = BENCH_DIR / "bench_peprs_raw.csv"
DEFAULT_SUMMARY = BENCH_DIR / "bench_peprs_summary.csv"

# Child program: load one PEP in a fresh interpreter, measure time + peak RSS,
# and print a single JSON line. Kept dependency-free apart from peprs itself.
_CHILD = r"""
import gc, json, resource, sys, time

config_path, schema_path, do_validate = sys.argv[1], sys.argv[2], sys.argv[3] == "1"

def peak_rss_bytes():
    v = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    return v if sys.platform == "darwin" else v * 1024  # macOS: bytes, Linux: KB

from peprs import Project
try:
    from peprs.eido import validate_project
except Exception:
    validate_project = None

baseline = peak_rss_bytes()          # after imports, before loading this PEP
gc.collect()

t0 = time.perf_counter()
proj = Project(config_path)
init_t = time.perf_counter() - t0

try:
    n = len(proj.samples)            # also forces materialization
except Exception:
    n = -1

if do_validate and validate_project is not None:
    t0 = time.perf_counter()
    try:
        validate_project(proj, schema_path)
        passed = True
    except Exception:
        passed = False
    val_t = time.perf_counter() - t0
else:
    val_t, passed = 0.0, None

peak = peak_rss_bytes()
print(json.dumps({
    "n_samples": n,
    "init_time_s": init_t,
    "validation_time_s": val_t,
    "validation_passed": passed,
    "peak_rss_bytes": peak,
    "baseline_rss_bytes": baseline,
    "load_rss_bytes": max(0, peak - baseline),
}))
"""


def measure(config_path: Path, schema_path: Path, do_validate: bool) -> dict:
    """Run one isolated measurement in a fresh subprocess; return parsed metrics."""
    proc = subprocess.run(
        [sys.executable, "-c", _CHILD, str(config_path), str(schema_path),
         "1" if do_validate else "0"],
        capture_output=True, text=True,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"child failed (rc={proc.returncode}):\n{proc.stderr.strip()}")
    # The child prints exactly one JSON line; ignore any stray warning lines.
    line = next(l for l in reversed(proc.stdout.splitlines()) if l.strip().startswith("{"))
    return json.loads(line)


def run(paths, schema_path, runs, do_validate):
    results = []
    for n, path in paths:
        if not path.exists():
            print(f"! {path} missing - run generate_peps.py first; skipping size {n}",
                  file=sys.stderr)
            continue
        print(f"\n=== {n:,} samples ({path}) ===")
        for runi in range(1, runs + 1):
            try:
                m = measure(path, schema_path, do_validate)
            except Exception as e:
                print(f"  run {runi} | FAILED: {e}", file=sys.stderr)
                continue
            results.append({
                "size": n,
                "path": str(path),
                "library": "peprs",
                "run": runi,
                "n_samples": m["n_samples"],
                "init_time_s": f"{m['init_time_s']:.6f}",
                "peak_rss_bytes": m["peak_rss_bytes"],
                "load_rss_bytes": m["load_rss_bytes"],
                "validation_time_s": f"{m['validation_time_s']:.6f}",
                "validation_passed": "" if m["validation_passed"] is None else m["validation_passed"],
            })
            print(f"  run {runi} | {m['n_samples']:>9,} | init {m['init_time_s']:8.4f}s"
                  f" | peak {m['peak_rss_bytes']/1e6:7.1f}MB | load {m['load_rss_bytes']/1e6:7.1f}MB"
                  f" | validate {m['validation_time_s']:8.4f}s | passed={m['validation_passed']}")
    return results


def summarize(results):
    from collections import defaultdict
    groups = defaultdict(list)
    for r in results:
        groups[r["size"]].append(r)

    summary = []
    for size, rows in sorted(groups.items()):
        summary.append({
            "size": size,
            "library": "peprs",
            "n_runs": len(rows),
            "n_samples": int(rows[0]["n_samples"]),
            "median_init_time_s": statistics.median(float(r["init_time_s"]) for r in rows),
            "median_peak_rss_bytes": int(statistics.median(int(r["peak_rss_bytes"]) for r in rows)),
            "median_load_rss_bytes": int(statistics.median(int(r["load_rss_bytes"]) for r in rows)),
            "median_validation_time_s": statistics.median(float(r["validation_time_s"]) for r in rows),
            "validation_passed": rows[0]["validation_passed"],
        })
    return summary


def report(summary, do_validate):
    sizes = [r["size"] for r in summary]

    def table(title, fmt):
        print(f"\n### {title}\n")
        print("| peprs | " + " | ".join(f"{s:,}" for s in sizes) + " |")
        print("|" + "---|" * (len(sizes) + 1))
        print("| value | " + " | ".join(fmt(r) for r in summary) + " |")

    table("Initialization Time (seconds)", lambda r: f"{r['median_init_time_s']:.3f}")
    table("Peak Memory (MB)", lambda r: f"{r['median_peak_rss_bytes']/1e6:.1f}")
    if do_validate:
        table("Validation Time (seconds)", lambda r: f"{r['median_validation_time_s']:.3f}")


def write_csv(rows, path, fieldnames):
    if not rows:
        print(f"(nothing to write to {path})")
        return
    with Path(path).open("w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=fieldnames)
        w.writeheader()
        for row in rows:
            w.writerow({k: row.get(k, "") for k in fieldnames})
    print(f"wrote {path}")


def parse_args():
    p = argparse.ArgumentParser(description="peprs-only benchmark (isolated subprocess per load).")
    p.add_argument("--sizes", type=int, nargs="+", default=DEFAULT_SIZES)
    p.add_argument("--runs", type=int, default=DEFAULT_RUNS)
    p.add_argument("--peps-dir", type=Path, default=DEFAULT_PEPS_DIR)
    p.add_argument("--schema", type=Path, default=None,
                   help="Eido schema (default: <peps-dir>/encode_schema.yaml).")
    p.add_argument("--no-validate", action="store_true", help="Skip validation timing.")
    p.add_argument("--generate", action="store_true", help="Generate missing PEPs first.")
    p.add_argument("--raw-output", type=Path, default=DEFAULT_RAW)
    p.add_argument("--summary-output", type=Path, default=DEFAULT_SUMMARY)
    return p.parse_args()


def main():
    args = parse_args()
    sizes = sorted(set(args.sizes))
    schema = args.schema or (args.peps_dir / "encode_schema.yaml")
    do_validate = not args.no_validate

    if args.generate:
        import generate_peps
        generate_peps.generate(sizes, generate_peps.DEFAULT_SOURCE,
                               generate_peps.DEFAULT_BASE_CONFIG, args.peps_dir, force=False)

    paths = [(n, args.peps_dir / f"pep_{n}" / "config.yaml") for n in sizes]
    print(f"peprs-only benchmark | runs={args.runs} sizes={sizes}\nschema={schema}")

    results = run(paths, schema, args.runs, do_validate)
    if not results:
        sys.exit("No results produced.")

    write_csv(results, args.raw_output, [
        "size", "path", "library", "run", "n_samples",
        "init_time_s", "peak_rss_bytes", "load_rss_bytes",
        "validation_time_s", "validation_passed",
    ])
    summary = summarize(results)
    write_csv(summary, args.summary_output, [
        "size", "library", "n_runs", "n_samples",
        "median_init_time_s", "median_peak_rss_bytes", "median_load_rss_bytes",
        "median_validation_time_s", "validation_passed",
    ])
    report(summary, do_validate)


if __name__ == "__main__":
    main()
