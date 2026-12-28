"""Benchmark peprs vs peppy (+eido) on the generated ENCODE PEPs.

For every PEP size it measures, per run:

- initialization time (loading the project and applying sample modifiers)
- validation time against an eido schema (peprs.eido for peprs, eido for peppy)
- memory delta during init (best effort; needs psutil, else reported empty)

Each (size, library) is repeated ``--runs`` times (default 3). Raw per-run rows
are written to a CSV, then the **median** across runs is taken per
(size, library) - matching the methodology described in the README - and
printed as README-style Init/Validation tables with peppy/peprs speedups.

Generate the PEPs first:

    python bench/generate_peps.py

Then run (from anywhere; paths resolve relative to this file):

    python bench/run_bench.py                      # all sizes, 3 runs, both libs
    python bench/run_bench.py --sizes 5 100 1000   # subset
    python bench/run_bench.py --libs peprs         # peprs only (no peppy/eido)
    python bench/run_bench.py --generate           # generate missing PEPs first

Requires ``peprs``; ``peppy`` and ``eido`` are needed only for the peppy columns.
"""

from __future__ import annotations

import argparse
import csv
import gc
import os
import statistics
import sys
import time
from collections import defaultdict
from pathlib import Path

BENCH_DIR = Path(__file__).resolve().parent
DEFAULT_PEPS_DIR = BENCH_DIR / "peps"
DEFAULT_SIZES = [5, 20, 100, 500, 1_000, 5_000, 10_000, 50_000, 100_000, 600_000, 1_000_000]
DEFAULT_RUNS = 3
DEFAULT_RAW = BENCH_DIR / "bench_raw_results.csv"
DEFAULT_SUMMARY = BENCH_DIR / "bench_summary.csv"


# --------------------------------------------------------------------------- #
# Library adapters
# --------------------------------------------------------------------------- #

def load_peprs():
    # peprs projects are validated with peprs' own eido implementation.
    from peprs import Project
    try:
        from peprs.eido import validate_project as validate
    except Exception:
        validate = None
    return Project, validate


def load_peppy():
    # peppy projects are validated with peppy's own eido: peppy.eido in peppy>=0.50
    # (where the standalone `eido` package was merged in), falling back to the
    # deprecated standalone `eido` package for older peppy installs.
    from peppy import Project
    validate = None
    try:
        from peppy.eido import validate_project as validate
    except Exception:
        try:
            from eido import validate_project as validate
        except Exception:
            validate = None
    return Project, validate


ADAPTERS = {"peprs": load_peprs, "peppy": load_peppy}


def _rss_bytes():
    """Current process RSS in bytes, or None if unavailable."""
    try:
        import psutil
        return psutil.Process(os.getpid()).memory_info().rss
    except Exception:
        try:
            import resource
            peak = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
            # ru_maxrss is bytes on macOS, kilobytes on Linux.
            return peak if sys.platform == "darwin" else peak * 1024
        except Exception:
            return None


def bench_init(Project, path):
    """Return (project, elapsed_s, mem_delta_bytes_or_None)."""
    gc.collect()
    before = _rss_bytes()
    start = time.perf_counter()
    project = Project(str(path))
    elapsed = time.perf_counter() - start
    after = _rss_bytes()
    mem = None if (before is None or after is None) else max(0, after - before)
    return project, elapsed, mem


def bench_validate(validate, project, schema_path):
    """Return (elapsed_s, passed_or_None). None means validation was unavailable."""
    if validate is None:
        return 0.0, None
    start = time.perf_counter()
    try:
        validate(project, str(schema_path))
        passed = True
    except Exception:
        passed = False
    return time.perf_counter() - start, passed


def sample_count(project):
    try:
        return len(project.samples)
    except Exception:
        return len(project)


# --------------------------------------------------------------------------- #
# Running
# --------------------------------------------------------------------------- #

def run(paths, schema_path, libs, runs, do_validate):
    # Resolve adapters up front so a missing library fails fast / is skipped.
    active = {}
    for lib in libs:
        try:
            active[lib] = ADAPTERS[lib]()
        except Exception as e:
            print(f"! skipping '{lib}': {type(e).__name__}: {e}", file=sys.stderr)
    if not active:
        sys.exit("No usable libraries. Install peprs (and peppy for the peppy columns).")

    if do_validate:
        for lib, (_, validate) in active.items():
            if validate is None:
                hint = ("upgrade peppy (provides peppy.eido) or `pip install eido`"
                        if lib == "peppy" else "check the peprs.eido import")
                print(f"! '{lib}': no eido validator importable - validation will be "
                      f"SKIPPED (reported as validate 0.0000s, passed=None). To fix: {hint}.",
                      file=sys.stderr)

    results = []
    for n, path in paths:
        if not path.exists():
            print(f"! {path} missing - run generate_peps.py first; skipping size {n}",
                  file=sys.stderr)
            continue
        print(f"\n=== {n:,} samples ({path}) ===")
        for runi in range(1, runs + 1):
            for lib, (Project, validate) in active.items():
                project, init_t, mem = bench_init(Project, path)
                cnt = sample_count(project)
                if do_validate:
                    val_t, passed = bench_validate(validate, project, schema_path)
                else:
                    val_t, passed = 0.0, None
                del project
                results.append({
                    "size": n,
                    "path": str(path),
                    "library": lib,
                    "run": runi,
                    "n_samples": cnt,
                    "init_time_s": f"{init_t:.6f}",
                    "memory_bytes": "" if mem is None else mem,
                    "validation_time_s": f"{val_t:.6f}",
                    "validation_passed": "" if passed is None else passed,
                })
                mem_s = "   n/a" if mem is None else f"{mem / 1e6:7.1f}MB"
                print(f"  run {runi} | {lib:5s} | {cnt:>9,} | init {init_t:8.4f}s"
                      f" | {mem_s} | validate {val_t:8.4f}s | passed={passed}")
    return results, list(active)


# --------------------------------------------------------------------------- #
# Summary (median across runs) + README-style tables
# --------------------------------------------------------------------------- #

def summarize(results):
    groups = defaultdict(list)
    for r in results:
        groups[(r["size"], r["library"])].append(r)

    summary = []
    for (size, lib), rows in groups.items():
        summary.append({
            "size": size,
            "library": lib,
            "n_runs": len(rows),
            "n_samples": int(rows[0]["n_samples"]),
            "median_init_time_s": statistics.median(float(r["init_time_s"]) for r in rows),
            "median_validation_time_s": statistics.median(float(r["validation_time_s"]) for r in rows),
            "validation_passed": rows[0]["validation_passed"],
        })
    summary.sort(key=lambda r: (r["size"], r["library"]))
    return summary


def _pivot_table(summary, libs, metric, title):
    sizes = sorted({r["size"] for r in summary})
    by = {(r["size"], r["library"]): r[metric] for r in summary}

    print(f"\n### {title}\n")
    head = "| Library | " + " | ".join(f"{s:,}" for s in sizes) + " |"
    sep = "|" + "---|" * (len(sizes) + 1)
    print(head)
    print(sep)
    for lib in libs:
        cells = []
        for s in sizes:
            v = by.get((s, lib))
            cells.append("—" if v is None else f"{v:.3f}")
        print(f"| {lib} | " + " | ".join(cells) + " |")

    if "peppy" in libs and "peprs" in libs:
        cells = []
        for s in sizes:
            p, r = by.get((s, "peppy")), by.get((s, "peprs"))
            cells.append(f"{p / r:.0f}x" if p and r and r > 0 else "—")
        print(f"| **speedup** | " + " | ".join(f"**{c}**" for c in cells) + " |")


def report(summary, libs):
    _pivot_table(summary, libs, "median_init_time_s", "Initialization Time (seconds)")
    if any(r["median_validation_time_s"] > 0 for r in summary):
        _pivot_table(summary, libs, "median_validation_time_s", "Validation Time (seconds)")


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


# --------------------------------------------------------------------------- #

def parse_args():
    p = argparse.ArgumentParser(description="Benchmark peprs vs peppy (+eido).")
    p.add_argument("--sizes", type=int, nargs="+", default=DEFAULT_SIZES)
    p.add_argument("--runs", type=int, default=DEFAULT_RUNS)
    p.add_argument("--libs", nargs="+", default=["peprs", "peppy"],
                   choices=["peprs", "peppy"])
    p.add_argument("--peps-dir", type=Path, default=DEFAULT_PEPS_DIR)
    p.add_argument("--schema", type=Path, default=None,
                   help="Eido schema (default: <peps-dir>/encode_schema.yaml).")
    p.add_argument("--no-validate", action="store_true", help="Skip validation timing.")
    p.add_argument("--generate", action="store_true",
                   help="Generate any missing PEPs before running.")
    p.add_argument("--raw-output", type=Path, default=DEFAULT_RAW)
    p.add_argument("--summary-output", type=Path, default=DEFAULT_SUMMARY)
    return p.parse_args()


def main():
    args = parse_args()
    sizes = sorted(set(args.sizes))
    schema = args.schema or (args.peps_dir / "encode_schema.yaml")

    if args.generate:
        import generate_peps
        generate_peps.generate(sizes, generate_peps.DEFAULT_SOURCE,
                               generate_peps.DEFAULT_BASE_CONFIG, args.peps_dir, force=False)

    paths = [(n, args.peps_dir / f"pep_{n}" / "config.yaml") for n in sizes]

    print(f"Benchmarking libs={args.libs} runs={args.runs} sizes={sizes}")
    print(f"schema={schema}")

    results, libs = run(paths, schema, args.libs, args.runs, not args.no_validate)
    if not results:
        sys.exit("No results produced.")

    write_csv(results, args.raw_output, [
        "size", "path", "library", "run", "n_samples",
        "init_time_s", "memory_bytes", "validation_time_s", "validation_passed",
    ])

    summary = summarize(results)
    write_csv(summary, args.summary_output, [
        "size", "library", "n_runs", "n_samples",
        "median_init_time_s", "median_validation_time_s", "validation_passed",
    ])
    report(summary, libs)


if __name__ == "__main__":
    main()
