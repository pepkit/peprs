# Changes

This project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html) and [Keep a Changelog](https://keepachangelog.com/en/1.0.0/) format.

## [Unreleased]
### Changed:
- `append` and `imply` can set a list of values. If one attribute gets a list for some samples and a single value for others, the single value becomes a list of one, except with `typed=False`.
- `append` and `imply` keep numbers and booleans as they are, so `n: 5` gives `5` and not `"5"`. `imply` also accepts them under `if`.
- One wheel per platform now covers Python 3.11 and up. Wheels for PyPy, free-threaded Python and 32-bit Windows are gone, because polars has none for them.

### Fixed:
- An `imply` rule that changes the attribute its own `if` tests sets every value in `then`. The 0.4.0 notes list this, but the fix was not in that release.
- With `typed=False`, `append` keeps a value the sample table already has, as peppy does.

## [0.4.0] - 2026-12-24
### Added:
- `typed=False` for `Project(...)` and `from_dict` gives the sample values peppy gives: cells stay text, blank cells are empty text, and single values are not wrapped in lists.
- `expand_globs=True` for `Project(...)` expands `*` and `[` in derived paths to the matching files. `from_dict` takes it too.
- `peprs.peppy`: a `Project` that takes peppy's calls and gives peppy's sample values. Use `from peprs import peppy` in place of `import peppy`.
- `.tsv` files load wherever `.csv` files do.
- `Project` and `Sample` can be pickled and deep-copied.
- Wheels for Linux on ARM (`aarch64`) and for Alpine (`musllinux`).
- `Project()` with no path gives an empty project, and Python code can subclass `peprs.Project`.

### Changed:
- Sample and subsample names are always text: `1` in a table is now `"1"`, and `007` keeps its zeros.
- The text of an `EidoValidationError` lists each error with its path and samples.

### Fixed:
- `validate_input_files` checks the `tangible` and `files` attributes listed under `properties.samples.items`, where the eido specification puts them. `validate_project` still checks files only for a `tangible` list at the top level of the schema.
- An `imply` rule that changes the attribute its own `if` tests now sets every value in `then`.
- `duplicate`, `append` and `imply` add attributes in the order the config lists them, so chained `duplicate` rules give the same result every time. A `Sample` keeps its attributes in column order.
- `from_dict` accepts a column that holds a list for some samples and a single value for others, and columns that first appear or change type after row 100.
- A `derive` source naming a column the table lacks keeps `{name}` in the text instead of failing.
- These configs now load: no `pep_version`, a numeric `description`, `sample_modifiers` without a `sample_table`, `append` and `imply` with a list, number or boolean, and `remove`, `duplicate` or `derive` naming a missing column.

## [0.3.0] - 2026-11-23
### Added:
- `Project(path)` now falls back to loading `path` as a PEPHub registry (e.g. `"namespace/name:tag"`) when it is not a local YAML/CSV file.
- `Project.add_sample()`: append a single sample to the raw sample table (call `reprocess()` afterward to update processed samples).
- Mutable `Project.config`: edit configuration in place via the `Config` mapping.
- `Project.reprocess()`: re-run sample processing from the in-memory config and raw tables.
- `sample_table` and `subsample_table` properties.
- Amendments are executed automatically after a project is created.

### Changed:
- Updated to Polars 2.0 and added Python 3.10 support.

## [0.2.4] - 2026-07-05
### Fixed:
- Deserialization bug and column type identification in the WASM bindings.

## [0.2.3] - 2026-07-04
### Fixed:
- Config parser of subsample id columns.

## [0.2.2] - 2026-07-02
### Changed:
- Improved error reporting in the eido validation module.

## [0.2.1] - 2026-07-01
### Added:
- New PEPHub authentication/login system.
- `polars` as a Python dependency.

## [0.2.0] - 2026-04-17
### Added:
- `Project.from_sample_yaml()` constructor.
- `sample_name_colname` attribute and sample iteration via `samples`.

### Fixed:
- Validation no longer fails on not-found environment variables.

## [0.1.2] - 2026-04-05
### Added:
- URL schema support for eido and Windows wheels on PyPI.

### Fixed:
- Fetching the raw project in the Python bindings.

## [0.1.1] - 2026-04-04
### Added:
- WebAssembly (WASM) bindings.
- eido validation bindings (`validate_with_pydantic`) and CLI commands (`convert`, `inspect`).
- `Project.from_pandas()` constructor and samples retrieval as `Sample` objects.
- PyPI publishing workflow.

### Changed:
- Removed OpenSSL and reqwest dependencies.

## [0.1.0] - 2025-09-26
### Added:
- Initial release of the `peprs` Python bindings: PEP config/sample/subsample handling, sample modifiers (imply, derive), sample iterators, `from_polars`/`from_dict`/`from_pephub` constructors, and `to_dict`/`to_polars` export.
