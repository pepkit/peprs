# How to validate a project with an eido schema

Validation checks a project against a schema before you run a tool on it, so a missing attribute or file fails right away instead of halfway through a pipeline.
The examples validate the [example project](/peprs/howto-load/#the-example-project) against this schema, which requires a `genome` for every sample:

```yaml title="schema.yaml"
description: Samples for my pipeline
properties:
  samples:
    type: array
    items:
      type: object
      properties:
        sample_name:
          type: string
        protocol:
          type: string
        genome:
          type: string
      required:
        - sample_name
        - genome
required:
  - samples
```

To write your own schema, see [How to write an eido schema](/peprs/howto-write-schema/).
!!! info "Rust"
    The Rust examples need the `eido` feature of the `peprs` crate: `cargo add peprs --features eido`.

## Validate a project

=== "Python"

    ```python
    import peprs
    from peprs.eido import validate_project, EidoValidationError

    project = peprs.Project("project_config.yaml")

    try:
        validate_project(project, "schema.yaml")
        print("Validation successful.")
    except EidoValidationError as e:
        print(e)
    ```

    ```text
    Validation failed with 2 error(s):
      - /properties/genome: Required column 'genome' is missing from sample table
      - "genome" is a required property (samples: frog_1, frog_2)
    ```

=== "Rust"

    ```rust
    use peprs::core::project::Project;
    use peprs::eido::error::EidoError;

    fn main() -> Result<(), Box<dyn std::error::Error>> {
        let project = Project::from_config("project_config.yaml").build()?;

        match peprs::eido::validate(&project, "schema.yaml") {
            Ok(()) => println!("Validation successful."),
            Err(EidoError::Validation(errors)) => {
                for error in &errors {
                    println!("{error}");
                }
            }
            Err(other) => return Err(other.into()),
        }
        Ok(())
    }
    ```

    ```text
    project at /properties/genome: Required column 'genome' is missing from sample table
    sample 'frog_1' at : "genome" is a required property
    sample 'frog_2' at : "genome" is a required property
    ```

=== "Wasm"

    ```js
    import init, { WasmProject, validate } from "@databio/peprs";

    await init();

    const project = new WasmProject(JSON.stringify({
      config: { pep_version: "2.0.0" },
      samples: [
        { sample_name: "frog_1", protocol: "anySampleType", file: "data/frog1_data.txt" },
        { sample_name: "frog_2", protocol: "anySampleType", file: "data/frog2_data.txt" },
      ],
    }));

    const schema = await (await fetch("schema.json")).text();
    const result = validate(project, schema);
    console.log(result.valid); // false
    ```

    `validate()` takes the schema as a JSON string. It doesn't throw when the project is invalid; it returns `{ valid, errors }`, for example `{ valid: true, errors: [] }` for a valid project.

=== "CLI"

    ```bash
    peprs validate project_config.yaml -s schema.yaml
    ```

    ```text
    Validation failed with 3 error(s):
      - project at /properties/genome: Required column 'genome' is missing from sample table
      - sample 'frog_1' at : "genome" is a required property
      - sample 'frog_2' at : "genome" is a required property
    ```

    The command exits with code 1 when validation fails, so a script or CI job can stop on it.

When the project is valid, Python and Rust return without an error, `result.valid` is `true` in Wasm, and the CLI prints `Validation successful.`

## Use a schema from a URL

Instead of a file path, give the schema's URL:

=== "Python"

    ```python
    validate_project(project, "https://schema.databio.org/pep/2.1.0.yaml")
    ```

=== "Rust"

    ```rust
    peprs::eido::validate(&project, "https://schema.databio.org/pep/2.1.0.yaml")?;
    ```

=== "CLI"

    ```bash
    peprs validate project_config.yaml -s https://schema.databio.org/pep/2.1.0.yaml
    ```

In Wasm, `fetch` the schema and pass its text to `validate()`, as above.

## Use a schema defined in code

A schema can also be a dict (Python), a `serde_json` value (Rust), or a JSON string (Wasm). This one requires a `sample_name` and a `protocol`, which the example project has:

=== "Python"

    ```python
    schema = {
        "properties": {
            "samples": {
                "type": "array",
                "items": {"type": "object", "required": ["sample_name", "protocol"]},
            }
        }
    }
    validate_project(project, schema)
    ```

=== "Rust"

    ```rust
    use peprs::eido::schema::load_schema_from_value;
    use serde_json::json;

    let schema = load_schema_from_value(json!({
        "properties": {
            "samples": {
                "type": "array",
                "items": {"type": "object", "required": ["sample_name", "protocol"]}
            }
        }
    }))?;
    peprs::eido::validate_with_schema(&project, &schema)?;
    ```

=== "Wasm"

    ```js
    const result = validate(project, JSON.stringify({
      properties: {
        samples: {
          type: "array",
          items: { type: "object", required: ["sample_name", "protocol"] },
        },
      },
    }));
    ```

## Read the errors

=== "Python"

    `EidoValidationError.errors_by_type` groups the errors by category: `missing_required`, `missing_column`, `type_mismatch`, and `validation`.
    Each error has a `path`, a `message`, and, for sample errors, the `sample_names` it applies to:

    ```python
    try:
        validate_project(project, "schema.yaml")
    except EidoValidationError as e:
        for category, errors in e.errors_by_type.items():
            for error in errors:
                print(category, error["message"], error.get("sample_names"))
    ```

    ```text
    missing_column Required column 'genome' is missing from sample table None
    missing_required "genome" is a required property ['frog_1', 'frog_2']
    ```

=== "Rust"

    `EidoError::Validation` holds a list of `ValidationError`s, each with a `path`, a `message`, and an optional `sample_name`.

=== "Wasm"

    `result.errors` is a list of `{ path, message, sample_name }`:

    ```json
    [
      { "path": "/properties/genome", "message": "Required column 'genome' is missing from sample table" },
      { "path": "", "message": "\"genome\" is a required property", "sample_name": "frog_1" },
      { "path": "", "message": "\"genome\" is a required property", "sample_name": "frog_2" }
    ]
    ```

## Validate one sample or only the config

=== "Python"

    ```python
    from peprs.eido import validate_config, validate_sample

    validate_config(project, "schema.yaml")            # only the project config: passes
    validate_sample(project, "frog_1", "schema.yaml")  # one sample: raises, frog_1 has no genome
    ```

=== "Rust"

    ```rust
    // only the project config: passes
    peprs::eido::validate_project(&project, "schema.yaml")?;

    // only the samples: returns Err(EidoError::Validation(..)), the samples have no genome
    peprs::eido::validate_samples(&project, "schema.yaml")?;
    ```

=== "CLI"

    ```bash
    peprs validate project_config.yaml -s schema.yaml -n frog_1
    ```

## Check that input files exist

If the schema lists attributes under [`tangible`](/peprs/howto-write-schema/#mark-attributes-that-point-to-files), `validate_input_files()` checks that those files exist.
When the list is at the top level of the schema, as it is here, validating the project runs the check too, after the schema check passes.

This schema requires each sample's `file` to exist. The files of the example project (`data/frog1_data.txt`, `data/frog2_data.txt`) aren't there, so it fails:

```yaml title="files_schema.yaml"
description: The example project, with files that must exist
properties:
  samples:
    type: array
    items:
      type: object
      properties:
        file:
          type: string
      required:
        - file
tangible:
  - file
```

=== "Python"

    ```python
    from peprs.eido import PathAttrNotFoundError, validate_input_files

    try:
        validate_input_files(project, "files_schema.yaml")  # only the file check
    except PathAttrNotFoundError as e:
        for missing in e.missing_files:
            print(missing["sample_name"], missing["attribute"], missing["path"])
    ```

    ```text
    frog_1 file data/frog1_data.txt
    frog_2 file data/frog2_data.txt
    ```

    `validate_project()` runs the same check and raises the same `PathAttrNotFoundError`.

=== "Rust"

    ```rust
    use peprs::eido::error::EidoError;

    match peprs::eido::validate_input_files(&project, "files_schema.yaml") {
        Ok(()) => println!("All files exist."),
        Err(EidoError::MissingFiles(files)) => {
            for file in &files {
                println!("{file}");
            }
        }
        Err(other) => return Err(other.into()),
    }
    ```

    ```text
    sample 'frog_1': attribute 'file' references missing file 'data/frog1_data.txt'
    sample 'frog_2': attribute 'file' references missing file 'data/frog2_data.txt'
    ```

    `peprs::eido::validate()` runs the same check and returns the same `EidoError::MissingFiles`.

=== "CLI"

    `peprs validate` runs the file check too:

    ```bash
    peprs validate project_config.yaml -s files_schema.yaml
    ```

    ```text
    Missing required files (2):
      - sample 'frog_1': attribute 'file' references missing file 'data/frog1_data.txt'
      - sample 'frog_2': attribute 'file' references missing file 'data/frog2_data.txt'
    ```

!!! warning "Relative file paths"
    File paths are checked as they appear in the processed samples. A relative path is resolved from the directory you run the validation in, not from the config file.
    To store full paths without typing them in the sample table, use a [`derive` sample modifier](/spec/howto-eliminate-paths/).

## See also

- [How to write an eido schema](/peprs/howto-write-schema/)
- [How to validate with Pydantic](/peprs/howto-validate-pydantic/)
- [How to use peprs in Snakemake](/peprs/howto-snakemake/): validate before a workflow runs.
