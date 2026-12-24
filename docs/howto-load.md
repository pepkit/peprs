# How to load a project

A PEP is a project config (`project_config.yaml`) plus a sample table (`sample_table.csv`).
`peprs` reads both, applies the config's sample modifiers, and gives you a table of processed samples.
This guide shows every way to load a project.

## The example project

All how-to guides use this small project. Save the two files in one folder:

```yaml title="project_config.yaml"
pep_version: "2.0.0"
sample_table: sample_table.csv
description: "A basic pep project."
```

```csv title="sample_table.csv"
sample_name,protocol,file
frog_1,anySampleType,data/frog1_data.txt
frog_2,anySampleType,data/frog2_data.txt
```

The repository has the same project in [`example-peps/example_basic`](https://github.com/pepkit/peprs/tree/main/example-peps/example_basic), with two extra config settings that don't matter here.

## From a config file

=== "Python"

    ```python
    import peprs

    project = peprs.Project("project_config.yaml")
    print(project)
    ```

=== "Rust"

    ```rust
    use peprs::core::project::Project;

    fn main() -> Result<(), Box<dyn std::error::Error>> {
        let project = Project::from_config("project_config.yaml").build()?;
        println!("{}", project.samples);
        Ok(())
    }
    ```

=== "CLI"

    ```bash
    peprs inspect project_config.yaml
    ```

Output:

```text
shape: (2, 3)
┌─────────────┬───────────────┬─────────────────────┐
│ sample_name ┆ protocol      ┆ file                │
│ ---         ┆ ---           ┆ ---                 │
│ str         ┆ str           ┆ str                 │
╞═════════════╪═══════════════╪═════════════════════╡
│ frog_1      ┆ anySampleType ┆ data/frog1_data.txt │
│ frog_2      ┆ anySampleType ┆ data/frog2_data.txt │
└─────────────┴───────────────┴─────────────────────┘
```

The sample table path in the config is relative to the config file, so you can load the project from any directory.
`peprs inspect` also prints the PEP version, the number of samples, and the number of attributes.
In Python, the path can also be a `pathlib.Path`.

## From a sample table only

If you only have a CSV file, load it directly. `peprs` creates a default config for it.

=== "Python"

    ```python
    import peprs

    project = peprs.Project("sample_table.csv")
    ```

=== "Rust"

    ```rust
    use peprs::core::project::Project;

    let project = Project::from_csv("sample_table.csv")?.build()?;
    ```

=== "CLI"

    ```bash
    peprs inspect sample_table.csv
    ```

## From a URL

A CSV sample table can be loaded straight from a URL:

=== "Python"

    ```python
    import peprs

    url = "https://raw.githubusercontent.com/pepkit/example_peps/master/example_basic/sample_table.csv"
    project = peprs.Project(url)
    ```

=== "Rust"

    ```rust
    use peprs::core::project::Project;

    let url = "https://raw.githubusercontent.com/pepkit/example_peps/master/example_basic/sample_table.csv";
    let project = Project::from_csv(url)?.build()?;
    ```

=== "CLI"

    ```bash
    peprs inspect https://raw.githubusercontent.com/pepkit/example_peps/master/example_basic/sample_table.csv
    ```

## From PEPHub

[PEPHub](https://pephub.databio.org) stores projects under a registry path, `namespace/name:tag`.
If you leave out `:tag`, the `default` tag is used.

=== "Python"

    ```python
    import peprs

    project = peprs.Project("databio/example:default")
    ```

    `Project()` loads `path` from PEPHub when it isn't a `.yaml`, `.yml`, `.csv`, or `.tsv` file.
    To make it explicit, use `peprs.Project.from_pephub("databio/example:default")`.

=== "Wasm"

    ```js
    import init, { WasmProject } from "@databio/peprs";

    await init();

    const response = await fetch(
      "https://pephub-api.databio.org/api/v1/projects/databio/example?tag=default"
    );
    const project = new WasmProject(await response.text());
    console.log(project.len()); // 6
    ```

=== "CLI"

    ```bash
    peprs client pull databio/example:default -p peps/
    peprs inspect peps/databio_example_default/project_config.yaml
    ```

    `peprs client pull` saves the project to `<path>/<namespace>_<name>_<tag>/`.

For private projects, see [How to use PEPHub and private projects](/peprs/howto-pephub/).

## From data in memory

You can also build a project from data you already have.

=== "Python"

    ```python
    import polars as pl
    import peprs

    df = pl.DataFrame({
        "sample_name": ["frog_1", "frog_2"],
        "protocol": ["anySampleType", "anySampleType"],
    })

    project = peprs.Project.from_polars(df)
    ```

    Other constructors:

    - `peprs.Project.from_pandas(df)`: a pandas DataFrame.
    - `peprs.Project.from_dict({"config": {...}, "samples": [...]})`: a dict, such as the output of `project.to_dict(raw=True)`.
    - `peprs.Project.from_sample_yaml("samples.yaml")`: a YAML file with a list of samples.

=== "Rust"

    ```rust
    use peprs::core::project::Project;
    use polars::prelude::*;

    let df = df!(
        "sample_name" => ["frog_1", "frog_2"],
        "protocol" => ["anySampleType", "anySampleType"],
    )?;

    let project = Project::from_dataframe(df).build()?;
    ```

    This needs [`polars`](https://crates.io/crates/polars) as a dependency of your crate, at the same version `peprs` uses (0.55).
    Other constructors: `Project::from_sample_yaml(path)` for a YAML file with a list of samples, and `Project::from_memory(config, samples, subsamples)` for a config and DataFrames you already have.

=== "Wasm"

    ```js
    import init, { WasmProject } from "@databio/peprs";

    await init();

    const project = new WasmProject(JSON.stringify({
      config: { pep_version: "2.0.0", description: "A basic pep project." },
      samples: [
        { sample_name: "frog_1", protocol: "anySampleType", file: "data/frog1_data.txt" },
        { sample_name: "frog_2", protocol: "anySampleType", file: "data/frog2_data.txt" },
      ],
    }));
    ```

    The JSON needs a `config` object and a `samples` list, and can have a `subsamples` list.
    Sample modifiers in the config are applied.

## Look at the samples

=== "Python"

    ```python
    import peprs

    project = peprs.Project("project_config.yaml")

    print(len(project))          # 2
    print(project.description)   # A basic pep project.

    for sample in project.samples:
        print(sample.sample_name, sample.file)

    sample = project.get_sample("frog_1")
    print(sample.protocol)       # anySampleType
    print(sample["protocol"])    # anySampleType
    print(sample.to_dict())
    ```

    A `Sample` works with attribute access (`sample.protocol`) and dict access (`sample["protocol"]`, `sample.get()`, `sample.keys()`).

=== "Rust"

    ```rust
    use peprs::core::project::Project;

    fn main() -> Result<(), Box<dyn std::error::Error>> {
        let project = Project::from_config("project_config.yaml").build()?;

        println!("{}", project.len()); // 2
        println!("{:?}", project.get_description());

        for sample in project.iter_samples() {
            println!("{:?} {:?}", sample.get("sample_name"), sample.get("file"));
        }

        if let Some(sample) = project.get_sample("frog_1")? {
            println!("{:?}", sample.get("protocol"));
        }
        Ok(())
    }
    ```

    ```text
    2
    Some("A basic pep project.")
    Some(String("frog_1")) Some(String("data/frog1_data.txt"))
    Some(String("frog_2")) Some(String("data/frog2_data.txt"))
    Some(String("anySampleType"))
    ```

    A sample is a map from column names to Polars `AnyValue`s, so `sample.get()` returns an `Option<&AnyValue>`.

=== "Wasm"

    With the `project` created [from data in memory](#from-data-in-memory):

    ```js
    console.log(project.len());             // 2
    console.log(project.get_description()); // A basic pep project.
    console.log(project.to_json());         // processed samples as JSON
    ```

=== "CLI"

    ```bash
    peprs inspect project_config.yaml -n frog_1
    ```

    ```text
    file: "data/frog1_data.txt"
    sample_name: "frog_1"
    protocol: "anySampleType"
    ```

    The order of the attributes can change from run to run.

## Use a different sample name column

By default, the `sample_name` column identifies each sample. If your table uses another column, such as `id`, set `sample_table_index: id` in the config, or pass it when loading:

=== "Python"

    ```python
    project = peprs.Project("project_config.yaml", sample_table_index="id")
    ```

=== "Rust"

    ```rust
    let project = Project::from_config("project_config.yaml")
        .with_sample_table_index("id".to_string())
        .build()?;
    ```

=== "CLI"

    ```bash
    peprs inspect project_config.yaml --st-index id
    ```

## See also

- [How to use amendments](/peprs/howto-amendments/): load a variant of the project.
- [How to convert a project](/peprs/howto-convert/): get the samples as a DataFrame, a dict, or a file.
- [PEP specification](/spec/specification/): everything a config can contain.
