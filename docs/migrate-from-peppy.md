# From peppy to peprs: what changed and why

`peprs` is a ground-up rewrite of [peppy](https://pep.databio.org/peppy/) in Rust.
It reads the same PEPs and follows the same [specification](https://pep.databio.org/spec/specification/), but under the hood almost everything is new: a Rust core, sample tables stored in [Polars](https://pola.rs), and real column types.
`peprs.Project` itself is not a drop-in replacement for `peppy.Project`, but the `peprs.peppy` module covers the common calls.
This page starts with that module, then shows exactly what is different in `peprs.Project`, how to update your code, and why we made these choices.

## Drop-in module

Change the import and leave the rest of the code alone:

```python
from peprs import peppy  # was: import peppy

project = peppy.Project("project_config.yaml")
```

`peppy.Project` takes peppy's arguments and gives peppy's sample values. It is a subclass of `peprs.Project`, so tools that expect one of those accept it.

- **Covered:** `Project(cfg, ...)`, an empty `Project()`, `from_pandas`, `from_dict`, `to_dict`, `samples` as a list, and `sample_table` as a pandas DataFrame.
- **Not covered:** `from_sample_yaml` and `from_pephub` (they return a plain `peprs.Project`), editing samples, copying and pickling, merging repeated sample names, `deactivate_amendments`, TSV files, the eido and PEPhub client modules, peppy's exception classes, and private methods such as `_from_dict`.

Because a column has one type, a numeric column with blank cells becomes text when it comes from a DataFrame or a dictionary, and a one-item list in the sample table comes back as its value.

Like peppy, this module expands wildcards in derived paths. Do not use it for PEPs you do not trust.

## Peppy's values from `peprs.Project`

To get the same sample values as peppy, load the PEP with `Project(path, typed=False)`. That undoes rows 3, 5 and 13 below in `samples`, `get_sample()` and `to_dict()`.
Add `expand_globs=True` to expand `*` and `[` in derived paths to the matching files, as peppy does. Leave it off for PEPs you do not trust, because it puts the names of local files into the samples.

## What changed

| Topic | peppy | peprs | Impact and what to do |
|---|---|---|---|
| **1. Sample table storage** | pandas DataFrame | [Polars](https://pola.rs) DataFrame | Polars is the native format, so no conversion is needed.<br>**Fix:** Use `project.to_polars()` to get the processed samples |
| **2. pandas support** | `project.sample_table` (pandas) | `project.to_pandas()`. `project.sample_table` is **deprecated** and will be removed | `sample_table` emits a `DeprecationWarning`.<br>**Fix:** Replace `sample_table` with `to_polars()`, or with `to_pandas()`. `to_pandas()` and `sample_table` work only when pandas is installed |
| **3. Column types** | every value is a string | Polars **guesses types** from the CSV: `int`, `float`, `bool`, `str` | `"rep" + row["rep"]` raises `TypeError`. `"01"` becomes `1`, `TRUE` becomes `True`, and `== "1"` comparisons become `False`.<br>**Fix:** Convert to a string where you need text (`str(x)`, `pl.col("x").cast(pl.String)`). Leading zeros are lost when the file is read, and casting doesn't bring them back (`1` → `"1"`, not `"01"`). To keep every cell as text, use `typed=False` |
| **4. Schema types** (follows from 3) | `type: string` passes for `0`, `1`; `type: integer` fails | `type: string` **fails** for numeric columns; `type: integer` passes | Existing eido schemas can fail with `type_mismatch`.<br>**Fix:** Use the type the data actually has, or `anyOf: [{type: string}, {type: integer}]` |
| **5. Subsample (multi-value) columns** | several values → `list`, one value → `str` | `to_pandas()`: always a `numpy.ndarray`, even for one value (`array(['a.fq'])`). `to_polars()`: a `List` column. `Sample.attr`: always a `list`, even for one value (`['a.fq']`) | A column has one type. When some samples have several values, the column's type is a list, so every cell in it is a list, even when it holds one value. `isinstance(x, list)`, `x.endswith(...)`, `x == "..."` and `f"{x}"` behave differently.<br>**Fix:** Treat the cell as a list everywhere: `list(x)`, `x[0]`. Or use `typed=False`, where only samples with subsample rows get lists |
| **6. Pickling** | `Project` and `Sample` can be pickled and deep-copied | **Cannot be pickled** (`TypeError: cannot pickle 'builtins.Project'`). `copy.deepcopy` also fails | Fails when a `Project` or `Sample` is sent to another process (for example with `multiprocessing`), or anywhere it has to be pickled or copied.<br>**Fix:** Pass plain data instead: `sample.to_dict()`, `project.to_dict()`, or the DataFrame from `to_polars()`. All of these can be pickled |
| **7. Duplicate sample names** | rows with the same name are merged into one sample, with list values | **Not merged in the table.** `to_polars()`, `to_pandas()` and `samples` keep separate rows, and peprs logs a warning. `get_sample()` and `get_samples()` **do merge** them (see the note below) | Merging in the table would turn almost every column into a list column, so column types would be hard to predict. `df.loc[name, col]` returns a `Series`, not a value.<br>**Fix:** Put the extra values in a [subsample table](/spec/howto-multi-value-attributes/) |
| **8. Adding samples** | `add_samples(...)` updates the samples right away | `add_sample({...})` changes only the raw table | Without `reprocess()`, the new sample is missing from `to_polars()`, `samples` and `len()`.<br>**Fix:** Call `project.reprocess()` after `add_sample` |
| **9. Editing the config** | editing `config` does not re-apply the modifiers | editing `project.config[...]` saves the config but does not re-apply the modifiers | Modifier changes don't show up in the samples until `reprocess()`.<br>**Fix:** Call `project.reprocess()` after changing `sample_modifiers` or other structural keys |
| **10. Amendments** | `activate_amendments(...)` (str or list), `deactivate_amendments()`, `amendments` property, `list_amendments` property | `Project(path, amendments=[...])`, `activate_amendments([...])` (list only), `list_amendments()` (a **method**). No `deactivate_amendments()` | `activate_amendments` reloads the project from its config file, so **in-memory edits are lost** (added samples, config changes).<br>**Fix:** Pass a list. Call `list_amendments()` with brackets. To deactivate, load the project again |
| **11. `subsample_table`** | pandas DataFrame | Polars DataFrame, or `None` if the project has no subsamples | pandas-only calls fail.<br>**Fix:** Use Polars methods, or `.to_pandas()` |
| **12. `$VAR` in the `sample_table` path** | `sample_table: $DATA/samples.csv` is expanded | not expanded: Polars reads the path as written | Loading fails with `No such file or directory`.<br>**Fix:** Give `sample_table` a relative or absolute path. `$VAR` still works in `derive` sources |
| **13. Empty cells** | `''` (empty string). In merged subsample columns: `NaN` | `None` in `to_polars()` (null) and in `Sample` attributes. `NaN` in `to_pandas()` | `x == ""` checks become `False`.<br>**Fix:** Check for missing values instead: `x is None`, `pd.isna(x)`, or `pl.col("x").is_null()`. With `typed=False`, a blank cell is `''` |
| **14. Paths in `config`** | `config["sample_table"]` is an absolute path | `config["sample_table"]` is the path as written in the config, usually relative to the config file | Opening that path from another working directory fails.<br>**Fix:** Resolve it against the config file's folder: `Path(config_file).parent / project.config["sample_table"]` |

!!! warning "Duplicate sample names: the table and `get_sample` give different results"
    If the sample table has several rows with the same `sample_name`:

    - `samples`, `to_polars()` and `to_pandas()` **do not merge** them. You get one row per line of the table.
    - `get_sample()` and `get_samples()` **merge** them into one sample. Each attribute of a duplicated sample becomes a list (for example `R1: ['a1.fq', 'a2.fq']`), while samples with a single row keep plain values.

    So `len(project)` counts rows, not unique samples. To keep results consistent, put the extra values in a [subsample table](/spec/howto-multi-value-attributes/) instead of repeating sample names.

## Why we built it this way

### 🦀 Rust: one fast core for every language

peppy was pure Python. That made it easy to start with, but slow on big projects, and every other language needed its own reimplementation of the spec.

`peprs` puts all of the PEP logic in a single Rust core:

- **It's fast.** Loading, processing and validating are compiled code working on a Polars table, so even very large projects load quickly.
- **One engine, every interface.** The same core powers the Python package, the Rust crate, the `peprs` command-line tool, and the JavaScript (WebAssembly) bindings. Wherever you load a PEP, the same code processes it.
- **It's reliable.** Rust's type system catches whole classes of bugs at compile time, before a release ever reaches you.

### 🐻‍❄️ Polars: your samples are a real DataFrame

Polars is a fast, column-based DataFrame library, written in Rust.
That makes it a natural fit: the Rust core works on Polars tables directly, from reading the CSV to applying modifiers and merging subsamples.

When you call `to_polars()`, you get that same table as a Python Polars DataFrame, ready to filter, join, group and export.
That's why `to_polars()` is the recommended way to get your samples.

### 🔢 Typed columns: values you can use and validate

Every Polars column has exactly one data type.
That type could simply be text for every column, which is what peppy effectively did.
We chose to let Polars guess the type from the data instead, so `3` is a number and `true` is a boolean.

What you get:

- **Real type validation.** eido schemas can check `integer`, `number` and `boolean`, not just strings.
- **Values ready to use.** Numbers and booleans work in comparisons and arithmetic without manual casting.

The trade-off is that a guess is a guess: an ID like `001` or a replicate number becomes an integer, even if you meant it as text (see rows 3 and 4 above).

### 🧬 Duplicates: one row per line, multi-values in subsample tables

Because each column has one type, merging duplicate rows in the table would be messy.
A duplicated sample would hold a list in almost every column, while every other sample would hold single values.
To keep the table consistent, those columns would all have to become list columns, and their types would change just because one sample happens to be repeated.

So the table always keeps one row per line.
When a sample really has several values, put them in a subsample table: peprs then knows exactly which columns hold lists.

`get_sample()` and `get_samples()` are different: they return one sample at a time, as a dict-like object, where a field can be a list without touching any column type.
That's why they can merge duplicate names safely.

### 🪶 A lighter install: pandas is optional

Samples live in Polars, so `peprs` only requires `polars` and `pyarrow`.
pandas is needed only if you use `to_pandas()`, `from_pandas()` or the deprecated `sample_table`, so you install it only when you need it.
