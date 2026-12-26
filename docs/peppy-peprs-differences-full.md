# peppy vs peprs: all differences

Tested with peppy 0.40.8 and peprs 0.3.0. "Doc" marks whether the difference is in [`migrate-from-peppy.md`](migrate-from-peppy.md).

Some rows go away when the project is loaded with `typed=False`; those rows say so. The `peprs.peppy` module also covers rows 2, 24 and 25.

| # | Difference | peppy | peprs | Doc |
|---|---|---|---|---|
| 1 | Sample table storage | pandas | Polars (`to_polars()`) | ✅ |
| 2 | `sample_table` | main API | deprecated. Needs pandas; use `to_pandas()` | ✅ |
| 3 | Column types | all strings | Polars guesses `int`/`float`/`bool`/`str`; `"01"` becomes `1`, except in sample names. Matches peppy with `typed=False` | ✅ |
| 4 | Schema types | `type: string` passes for numbers | `type: string` fails for numeric columns | ✅ |
| 5 | Subsample columns | list, or `str` when there is one value | always a list/array, even for one value. Matches peppy with `typed=False` | ✅ |
| 6 | Pickling / deepcopy | works | `TypeError` in 0.3.0, now works | ✅ |
| 7 | Duplicate sample names | merged into lists | table keeps separate rows; `get_sample()`/`get_samples()` merge them | ✅ |
| 8 | Adding samples | `add_samples()` updates right away | `add_sample()` needs `reprocess()` afterwards | ✅ |
| 9 | Config edits | modifiers not re-applied | modifiers not re-applied; call `reprocess()` | ✅ |
| 10 | Amendments | str or list; `deactivate_amendments()`; `amendments` and `list_amendments` are properties | list only; no deactivate; `list_amendments()` is a method; activating reloads from file and loses in-memory edits | ✅ |
| 11 | `subsample_table` | pandas | Polars, or `None` | ✅ |
| 12 | `$VAR` in the `sample_table` path | expanded | not expanded (it still works in `derive`) | ✅ |
| 13 | Empty cells | `''`, or NaN in subsample columns | `None` (Polars, `Sample`), NaN (pandas). Matches peppy with `typed=False` | ✅ |
| 14 | `config["sample_table"]` | absolute path | as written (relative) | ✅ |
| 15 | Table is a copy | cached and editable in place | new copy on every call; in-place edits are lost; repeated `sample_table` calls are slow on big tables | – |
| 16 | Numeric sample names | `"1"` (str) | `1` (int) in 0.3.0, now `"1"` too | – |
| 17 | Type guessing looks at 10,000 rows | – | text after row 10,000 in a numeric column fails the load. Matches peppy with `typed=False` | – |
| 18 | TSV files | accepted (`.tsv`, `.txt`) | `ValueError` in 0.3.0, now `.tsv` works | – |
| 19 | Remote config URL | works | fails (a CSV URL works) | – |
| 20 | `append:` with a list value | works | not supported: raises an error. Modifier values stay single (string) values; put multi-value attributes in a subsample table, which keeps processing cheap on large tables | – |
| 21 | `sample_modifiers` without `sample_table` | loads | `ValueError` in 0.3.0, now works | – |
| 22 | `config` type | plain `dict` | `Config` mapping; `config.get("name")` returns `''` | – |
| 23 | `name` | taken from the folder name | `None` | – |
| 24 | `to_dict()` | includes the config (`project` key) | samples only, unless `raw=True` | – |
| 25 | `samples` | `list` | `SamplesIter`; no slicing | – |
| 26 | `Sample` | can be changed | read-only | – |
| 27 | `subsample_name` column | in the merged table | missing. Matches peppy with `typed=False` | – |
| 28 | Column order after `imply` | config order | different | – |
| 29 | `str(project)` | project summary | prints the table | – |
| 30 | Validation exception | `eido.exceptions.EidoValidationError` | `peprs.eido.EidoValidationError`. In 0.3.0 its message only counted the errors, now it lists them | – |
| 31 | Schema `tangible` | read from `samples.items` | read only from the top level in 0.3.0, now from both. `validate_project` checks the files only for a top-level list | – |
| 32 | Schema relative `imports` | resolved against the current directory, usually fails | resolved against the schema's folder (better) | – |
| 33 | `pathlib.Path` input | fails | works (better) | – |
| 34 | Error types | `OSError`/`ValueError` with peppy messages | different exception types and messages (e.g. `RuntimeError`, `OSError (os error 2)`) | – |
| 35 | Missing peppy APIs | – | no `remove_samples`, `defer_samples_creation`, `copy()`, `amendments`, `config_file`, `sample_table_index`, `project[...]`, `peppy.const`, `peppy.utils`, `peppy.exceptions`, `validate_sample` by index, `validate_original_samples`, eido filters, full PEPHub client | – |
| 36 | Dependencies | pandas required | polars + `pyarrow>=24`; pandas optional (without it, `to_pandas()` gives an unclear `AttributeError`) | partly ("Why" section) |
| 37 | Platforms | pure Python, installs anywhere | wheels for x86_64 and, after 0.3.0, ARM and Alpine (musl). Linux needs glibc 2.28 or newer, because `pyarrow` does | – |
