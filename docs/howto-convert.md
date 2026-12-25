# How to convert a project

Once a project is loaded, you can get its samples as a DataFrame, a dict, a string, or a file, in the format your next tool needs.
The examples use the [example project](/peprs/howto-load/#the-example-project).

These conversions give you the **processed samples**: the sample table after sample modifiers and amendments are applied.
To save the whole project (config and sample tables) instead, see [Save the whole project](#save-the-whole-project).

## To a DataFrame

=== "Python"

    ```python
    import peprs

    project = peprs.Project("project_config.yaml")

    samples = project.to_polars()  # Polars DataFrame
    samples = project.to_pandas()  # pandas DataFrame
    ```

    `to_pandas()` needs pandas installed. Its DataFrame is indexed by sample name and keeps `sample_name` as a column too, so both `df["protocol"]` and `df.loc["frog_1"]` work:

    ```text
                sample_name       protocol                 file
    sample_name
    frog_1           frog_1  anySampleType  data/frog1_data.txt
    frog_2           frog_2  anySampleType  data/frog2_data.txt
    ```

!!! info
    To get the sample table as it is in the CSV file, before sample modifiers, use `to_polars(raw=True)` or `to_pandas(raw=True)` in Python, and `project.samples_raw` in Rust.

## To a Python dict

```python
project.to_dict()
# {'samples': [{'sample_name': 'frog_1', 'protocol': 'anySampleType', 'file': 'data/frog1_data.txt'},
#              {'sample_name': 'frog_2', 'protocol': 'anySampleType', 'file': 'data/frog2_data.txt'}]}
```

!!! info
    - `to_dict(by_sample=False)` gives one list per column instead of one dict per sample.
    - `to_dict(raw=True)` gives the raw project: the `config` and the unprocessed `samples` (and `subsamples`, if any). `peprs.Project.from_dict()` loads it back.

## To a YAML, JSON, or CSV string

=== "Python"

    ```python
    print(project.to_yaml_string())
    print(project.to_json_string())
    print(project.to_csv_string())
    ```

=== "Rust"

    ```rust
    println!("{}", project.to_yaml_string()?);
    println!("{}", project.to_json_string()?);
    println!("{}", project.to_csv_string()?);
    ```

=== "Wasm"

    ```js
    console.log(project.to_json());
    console.log(project.to_csv());
    ```

=== "CLI"

    ```bash
    peprs convert project_config.yaml -f yaml
    peprs convert project_config.yaml -f json
    peprs convert project_config.yaml -f csv
    ```
    
    !!! info
        Without `-p`, `peprs convert` prints to the terminal, for projects with fewer than 100 samples.

The YAML output looks like this:

```yaml
- sample_name: frog_1
  protocol: anySampleType
  file: data/frog1_data.txt
- sample_name: frog_2
  protocol: anySampleType
  file: data/frog2_data.txt
```

## To a YAML, JSON, or CSV file

=== "Python"

    ```python
    project.write_yaml("samples.yaml")
    project.write_json("samples.json")
    project.write_csv("samples.csv")
    ```

=== "Rust"

    ```rust
    let mut project = Project::from_config("project_config.yaml").build()?;

    project.write_yaml("samples.yaml")?;
    project.write_json("samples.json")?;
    project.write_csv("samples.csv")?;
    ```

=== "CLI"

    ```bash
    peprs convert project_config.yaml -f yaml -p samples.yaml
    ```

## Save the whole project

To save the project itself, with its config and sample tables, write the raw project to a folder or a zip file:

=== "Python"

    ```python
    project.write_raw("backup/")
    project.write_raw("backup.zip", zipped=True)
    ```

=== "Rust"

    ```rust
    project.write_raw("backup/", None)?;
    project.write_raw("backup.zip", Some(true))?;

    // only the config: writes config_only/project_config.yaml
    std::fs::create_dir_all("config_only")?;
    project.write_config_yaml("config_only")?;
    ```

    `write_config_yaml()` takes a folder, which must already exist, and writes `project_config.yaml` into it.

The folder contains `project_config.yaml` and `sample_table.csv` (plus the subsample tables, if any), and loads like any other project:

```python
copy = peprs.Project("backup/project_config.yaml")
```

Use this after you [add samples](/peprs/howto-add-samples/) or [edit the config](/peprs/howto-edit-config/) to keep the changes.

## See also

- [How to load a project](/peprs/howto-load/): including from DataFrames and dicts.
