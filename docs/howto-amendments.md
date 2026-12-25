# How to use amendments

Amendments keep several variants of a project in one config file, for example a test run and a full run, or two sequencing libraries.
An amendment only changes the project when you activate it.
This guide shows how to activate amendments with `peprs`. To learn how to write them, see [How to store many projects in one file](/spec/howto-amendments/).

## Example config

This project has a default sample table and two amendments that swap it for another one:

```yaml title="project_config.yaml"
pep_version: "2.0.0"
sample_table: sample_table.csv
project_modifiers:
  amend:
    newLib:
      sample_table: sample_table_newLib.csv
    newLib2:
      sample_table: sample_table_newLib2.csv
```

The full example, with the three sample tables, is in [`example-peps/example_amendments1`](https://github.com/pepkit/peprs/tree/main/example-peps/example_amendments1).
In it, the `protocol` column is `RRBS` in the default table, `ABCD` in `newLib`, and `EFGH` in `newLib2`.

## Activate amendments when loading

=== "Python"

    ```python
    import peprs

    project = peprs.Project("project_config.yaml", amendments=["newLib"])
    print(project.to_polars()["protocol"].to_list())
    # ['ABCD', 'ABCD', 'ABCD', 'ABCD']
    ```

=== "Rust"

    ```rust
    use peprs::core::project::Project;

    fn main() -> Result<(), Box<dyn std::error::Error>> {
        let project = Project::from_config("project_config.yaml")
            .with_amendments(&["newLib".to_string()])
            .build()?;
        println!("{}", project.samples);
        Ok(())
    }
    ```

    ```text
    shape: (4, 6)
    ┌─────────────┬──────────┬──────────┬──────┬───────────┬─────────────┐
    │ sample_name ┆ protocol ┆ organism ┆ time ┆ file_path ┆ external_id │
    │ ---         ┆ ---      ┆ ---      ┆ ---  ┆ ---       ┆ ---         │
    │ str         ┆ str      ┆ str      ┆ i64  ┆ str       ┆ str         │
    ╞═════════════╪══════════╪══════════╪══════╪═══════════╪═════════════╡
    │ pig_0h      ┆ ABCD     ┆ pig      ┆ 0    ┆ source1   ┆ id_001      │
    │ pig_1h      ┆ ABCD     ┆ pig      ┆ 1    ┆ source1   ┆ id_002      │
    │ frog_0h     ┆ ABCD     ┆ frog     ┆ 0    ┆ source1   ┆ id_003      │
    │ frog_1h     ┆ ABCD     ┆ frog     ┆ 1    ┆ source1   ┆ id_004      │
    └─────────────┴──────────┴──────────┴──────┴───────────┴─────────────┘
    ```

=== "CLI"

    ```bash
    peprs inspect project_config.yaml --amendments newLib
    ```

    `--amendments` works the same way with `peprs validate` and `peprs convert`.

To activate several amendments, list them all: `amendments=["newLib", "newLib2"]` or `--amendments newLib newLib2`.
They are applied in the order you give, so when two amendments set the same key, the last one wins.
Here, `protocol` would be `EFGH`.

An amendment name that isn't in the config raises an error.

## List the amendments in a project

=== "Python"

    ```python
    import peprs

    project = peprs.Project("project_config.yaml")
    print(project.list_amendments())
    # ['newLib', 'newLib2']
    ```

=== "Rust"

    ```rust
    let project = Project::from_config("project_config.yaml").build()?;
    println!("{:?}", project.list_amendments()?);
    // ["newLib", "newLib2"]
    ```

If the config defines no amendments, `list_amendments()` raises an error in Python and returns an `Err` in Rust.

## Activate amendments on a loaded project

=== "Python"

    ```python
    import peprs

    project = peprs.Project("project_config.yaml")
    project.activate_amendments(["newLib"])
    print(project.to_polars()["protocol"].to_list())
    # ['ABCD', 'ABCD', 'ABCD', 'ABCD']
    ```

=== "Rust"

    ```rust
    let mut project = Project::from_config("project_config.yaml").build()?;
    project.activate_amendments(&["newLib".to_string()])?;
    ```

!!! note
    `activate_amendments()` reloads the project from its config file with the amendments applied, so it works only for projects loaded from a config file.

## See also

- [How to store many projects in one file](/spec/howto-amendments/): writing amendments.
- [How to mix and match amendments](/spec/howto-mixmatch/): combining several amendments.
- [How to load a project](/peprs/howto-load/)
