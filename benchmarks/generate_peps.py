"""Generate benchmark PEPs of varying sizes from the ENCODE sample table.

Each generated PEP lives in ``bench/peps/pep_<N>/`` and contains:

- ``sample_table.csv`` - the first N rows of ``encode_bed_hg38.csv``. When N
  exceeds the number of available source rows, rows are cycled and a ``_c<k>``
  suffix is appended to ``sample_name`` so every sample name stays unique.
- ``config.yaml``       - a copy of ``encode_config.yaml`` repointed at the
  local ``sample_table.csv`` (so the "harder" append/derive/imply modifiers are
  applied for every size).

An eido validation schema is also written to ``bench/peps/encode_schema.yaml``.

The sizes mirror the README benchmark set, with the largest bumped to 1,000,000.

Usage (run from anywhere; paths resolve relative to this file):

    python bench/generate_peps.py                 # all default sizes
    python bench/generate_peps.py --sizes 5 100   # just a couple (handy for tests)
    python bench/generate_peps.py --force         # regenerate even if present
"""

from __future__ import annotations

import argparse
import csv
import sys
from pathlib import Path

# Mirrors the README benchmark sizes; largest bumped from 600k to 1M.
DEFAULT_SIZES = [5, 20, 100, 500, 1_000, 5_000, 10_000, 50_000, 100_000, 600_000, 1_000_000]

BENCH_DIR = Path(__file__).resolve().parent
DEFAULT_SOURCE = BENCH_DIR / "encode_bed_hg38.csv"
DEFAULT_BASE_CONFIG = BENCH_DIR / "encode_config.yaml"
DEFAULT_OUT_DIR = BENCH_DIR / "peps"
SCHEMA_NAME = "encode_schema.yaml"

# Validation schema. ``input_file`` is a *derived* attribute, so requiring it
# also exercises the derive modifier during validation.
SCHEMA_TEXT = """description: ENCODE BED benchmark schema (eido)
properties:
  samples:
    type: array
    items:
      type: object
      properties:
        sample_name:
          type: string
        genome:
          type: string
        assay:
          type: string
        input_file:
          type: string
        input_type:
          type: string
        species_name:
          type: string
      required:
        - sample_name
        - genome
        - input_file
required:
  - samples
"""


def render_config(base_text: str, n: int) -> str:
    """Return the base config repointed at the local sample table for size ``n``."""
    out = []
    for line in base_text.splitlines():
        if line.startswith("sample_table:"):
            out.append("sample_table: sample_table.csv")
        elif line.startswith("name:"):
            out.append(f"name: encode_files_{n}")
        elif line.startswith("description:"):
            out.append(f"description: ENCODE benchmark PEP with {n} samples")
        else:
            out.append(line)
    return "\n".join(out) + "\n"


def write_sample_table(source: Path, dest: Path, n: int) -> int:
    """Write ``n`` rows to ``dest``, cycling the source and uniquifying names.

    Streams row-by-row so memory stays flat regardless of ``n``. Returns the
    number of data rows written.
    """
    with source.open(newline="") as fin:
        header = next(csv.reader(fin))

    written = 0
    copy = 0
    with dest.open("w", newline="") as fout:
        writer = csv.writer(fout)
        writer.writerow(header)
        while written < n:
            with source.open(newline="") as fin:
                reader = csv.reader(fin)
                next(reader)  # skip header
                for row in reader:
                    if written >= n:
                        break
                    if copy > 0:
                        # Cycled copy: keep sample_name (col 0) unique.
                        row = list(row)
                        row[0] = f"{row[0]}_c{copy}"
                    writer.writerow(row)
                    written += 1
            copy += 1
    return written


def generate(sizes, source, base_config, out_dir, force):
    if not source.exists():
        sys.exit(f"Source sample table not found: {source}")
    if not base_config.exists():
        sys.exit(f"Base config not found: {base_config}")

    base_text = base_config.read_text()
    out_dir.mkdir(parents=True, exist_ok=True)

    schema_path = out_dir / SCHEMA_NAME
    schema_path.write_text(SCHEMA_TEXT)
    print(f"schema -> {schema_path}")

    for n in sizes:
        pep_dir = out_dir / f"pep_{n}"
        table_path = pep_dir / "sample_table.csv"
        config_path = pep_dir / "config.yaml"

        if table_path.exists() and config_path.exists() and not force:
            print(f"pep_{n:<9} skip (exists; use --force to regenerate)")
            continue

        pep_dir.mkdir(parents=True, exist_ok=True)
        config_path.write_text(render_config(base_text, n))
        rows = write_sample_table(source, table_path, n)
        print(f"pep_{n:<9} {rows:>8,} rows -> {table_path}")

    print(f"\nDone. {len(sizes)} PEP(s) under {out_dir}")


def parse_args():
    p = argparse.ArgumentParser(description="Generate benchmark PEPs from the ENCODE table.")
    p.add_argument("--sizes", type=int, nargs="+", default=DEFAULT_SIZES,
                   help="Sample counts to generate (default: README set up to 1,000,000).")
    p.add_argument("--source", type=Path, default=DEFAULT_SOURCE,
                   help="Source sample table CSV.")
    p.add_argument("--base-config", type=Path, default=DEFAULT_BASE_CONFIG,
                   help="Template PEP config to base each generated config on.")
    p.add_argument("--out", type=Path, default=DEFAULT_OUT_DIR,
                   help="Output directory for generated PEPs.")
    p.add_argument("--force", action="store_true",
                   help="Regenerate PEPs even if they already exist.")
    return p.parse_args()


def main():
    args = parse_args()
    generate(sorted(set(args.sizes)), args.source, args.base_config, args.out, args.force)


if __name__ == "__main__":
    main()
