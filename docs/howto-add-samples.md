# How to add samples

!!! danger "Not recommended for large projects"
    `add_sample()` works, but it isn't optimized: every call rebuilds the whole raw sample table, so adding many samples to a large project is slow, and unexpected bugs can happen.
    To add many samples, add them to the sample table (`sample_table.csv`) and load the project again.
    In Python, you can also take `project.to_dict(raw=True)`, extend its `samples` list, and load it with `peprs.Project.from_dict()`, which keeps the config and applies its sample modifiers.

You can add samples to a loaded project, apply the project's sample modifiers to them, and save the result.
The examples use the [example project](/peprs/howto-load/#the-example-project).

## Add a sample

Pass the sample as a mapping of attribute names to values, then call `reprocess()`:

=== "Python"

    ```python
    import peprs

    project = peprs.Project("project_config.yaml")

    project.add_sample({
        "sample_name": "frog_3",
        "protocol": "anySampleType",
        "file": "data/frog3_data.txt",
    })
    project.reprocess()

    print(len(project))  # 3
    ```

=== "Rust"

    ```rust
    use peprs::core::project::Project;
    use serde_json::json;

    fn main() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::from_config("project_config.yaml").build()?;

        project.add_sample(json!({
            "sample_name": "frog_3",
            "protocol": "anySampleType",
            "file": "data/frog3_data.txt",
        }))?;
        project.reprocess()?;

        println!("{}", project.len()); // 3
        Ok(())
    }
    ```

    This uses [`serde_json`](https://crates.io/crates/serde_json): `cargo add serde_json`.

!!! info "Why `reprocess()` is needed"
    `add_sample()` adds the sample to the **raw** sample table, the table as read from the CSV file.
    The processed samples, which `samples`, `to_polars()`, and the other conversions return, don't change until you call `reprocess()`.

    `reprocess()` rebuilds the processed samples from the raw table and the config, so the new sample gets the same sample modifiers as the others.
    For example, if the config [derives](/spec/howto-eliminate-paths/) a `file_path` from `{organism}` and `{time}`, the new sample gets its `file_path` only after `reprocess()`.
    `reprocess()` doesn't read anything from disk.

!!! tip
    If you add several samples, call `reprocess()` once at the end, not after each sample.

## New and missing attributes

A sample doesn't need every column of the table:

- an attribute the table doesn't have yet becomes a new column, empty for the existing samples;
- a column the new sample doesn't set is empty for that sample.

```python
project.add_sample({"sample_name": "frog_4", "organism": "frog"})
project.reprocess()
print(project)
```

```text
shape: (4, 4)
┌─────────────┬───────────────┬─────────────────────┬──────────┐
│ sample_name ┆ protocol      ┆ file                ┆ organism │
│ ---         ┆ ---           ┆ ---                 ┆ ---      │
│ str         ┆ str           ┆ str                 ┆ str      │
╞═════════════╪═══════════════╪═════════════════════╪══════════╡
│ frog_1      ┆ anySampleType ┆ data/frog1_data.txt ┆ null     │
│ frog_2      ┆ anySampleType ┆ data/frog2_data.txt ┆ null     │
│ frog_3      ┆ anySampleType ┆ data/frog3_data.txt ┆ null     │
│ frog_4      ┆ null          ┆ null                ┆ frog     │
└─────────────┴───────────────┴─────────────────────┴──────────┘
```

## Sample names must be unique

Adding a sample whose name is already in the table raises an error and leaves the project unchanged:

```python
project.add_sample({"sample_name": "frog_1"})
# RuntimeError: A sample with sample_name = 'frog_1' already exists in the raw sample table
```

## Save the result

The changes live in memory. To keep them, write the project to a folder or a zip file:

=== "Python"

    ```python
    project.write_raw("updated/")
    ```

=== "Rust"

    ```rust
    project.write_raw("updated/", None)?;
    ```

`updated/` then holds `project_config.yaml` and the new `sample_table.csv`.

## See also

- [How to edit the project config](/peprs/howto-edit-config/)
- [How to convert a project](/peprs/howto-convert/)
