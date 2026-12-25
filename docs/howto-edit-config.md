# How to edit the project config

You can read and change a project's config in memory, apply the changes to the samples, and save the result.
The examples use the [example project](/peprs/howto-load/#the-example-project).

## Read config values

=== "Python"

    ```python
    import peprs

    project = peprs.Project("project_config.yaml")

    print(project.config["description"])     # A basic pep project.
    print(project.config.get("genome", "n/a"))  # n/a
    print(project.config.keys())
    print(project.description)               # shortcut for the description
    ```

    `project.config` works like a dict: `config["key"]`, `config.get()`, `"key" in config`, `keys()`, `items()`.
    `config.to_dict()` returns a plain copy.

=== "Rust"

    ```rust
    use peprs::core::project::Project;

    fn main() -> Result<(), Box<dyn std::error::Error>> {
        let project = Project::from_config("project_config.yaml").build()?;

        println!("{:?}", project.get_description());
        println!("{:?}", project.get_name());

        // the whole config as JSON
        if let Some(config) = &project.config {
            println!("{:?}", config.raw);
        }
        Ok(())
    }
    ```

    ```text
    Some("A basic pep project.")
    None
    Some(Object {"pep_version": String("2.0.0"), "sample_table": String("sample_table.csv"), "description": String("A basic pep project.")})
    ```

    `config.raw` is the config as a `serde_json::Value`.

=== "Wasm"

    ```js
    console.log(project.get_name());
    console.log(project.get_description());
    ```

## Change a value

=== "Python"

    ```python
    project.config["description"] = "Frog samples"
    project.config.update({"name": "frogs", "genome": "hg38"})
    del project.config["genome"]

    print(project.name)          # frogs
    print(project.description)   # Frog samples
    ```

    `del project.config["key"]` removes a key, and assigning a dict to `project.config` replaces the whole config.

=== "Rust"

    ```rust
    use serde_json::json;

    let mut project = Project::from_config("project_config.yaml").build()?;

    project.set_name(Some("frogs".to_string()));
    project.set_description(Some("Frog samples".to_string()));

    if let Some(config) = project.config.as_mut() {
        config.set_raw_field("genome", json!("hg38"))?;
    }
    ```

    `set_raw_field()` takes a [`serde_json`](https://crates.io/crates/serde_json) value (`cargo add serde_json`), and `remove_raw_field("key")` removes a key.

Changes are made in place, so every later read of the config sees them.

## Change sample modifiers

!!! warning "Call `reprocess()` after changing sample modifiers"
    When you change a key that affects the samples, such as `sample_modifiers` or `sample_table`, the config is updated right away, but the samples are not.
    Call `reprocess()` to apply the new config to the samples.


=== "Python"

    ```python
    import peprs

    project = peprs.Project("project_config.yaml")

    project.config["sample_modifiers"] = {"append": {"organism": "frog"}}
    project.reprocess()

    print(project)
    ```

=== "Rust"

    ```rust
    use peprs::core::project::Project;
    use serde_json::json;

    fn main() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::from_config("project_config.yaml").build()?;

        if let Some(config) = project.config.as_mut() {
            config.set_raw_field("sample_modifiers", json!({"append": {"organism": "frog"}}))?;
        }
        project.reprocess()?;

        println!("{}", project.samples);
        Ok(())
    }
    ```

```text
shape: (2, 4)
┌─────────────┬───────────────┬─────────────────────┬──────────┐
│ sample_name ┆ protocol      ┆ file                ┆ organism │
│ ---         ┆ ---           ┆ ---                 ┆ ---      │
│ str         ┆ str           ┆ str                 ┆ str      │
╞═════════════╪═══════════════╪═════════════════════╪══════════╡
│ frog_1      ┆ anySampleType ┆ data/frog1_data.txt ┆ frog     │
│ frog_2      ┆ anySampleType ┆ data/frog2_data.txt ┆ frog     │
└─────────────┴───────────────┴─────────────────────┴──────────┘
```

!!! info
    `reprocess()` re-applies the sample modifiers and subsample tables to the in-memory sample table. It doesn't read anything from disk.
    See the [PEP specification](/spec/specification/) for the sample modifiers you can use.

## Save the config

The changes live in memory. To keep them, write the project to a folder:

=== "Python"

    ```python
    project.write_raw("edited/")
    ```

=== "Rust"

    ```rust
    project.write_raw("edited/", None)?;

    // or only the config, into a folder that already exists
    project.write_config_yaml("edited/")?;
    ```

`edited/project_config.yaml` then contains the new values:

```yaml
pep_version: 2.0.0
sample_table: sample_table.csv
description: A basic pep project.
sample_modifiers:
  append:
    organism: frog
name: ''
```

## See also

- [How to add samples](/peprs/howto-add-samples/)
- [How to use amendments](/peprs/howto-amendments/): switch between variants of a config.
