# How to validate a project with Pydantic

If your Python tool already uses [Pydantic](https://docs.pydantic.dev) models, you can validate a project against them directly, without writing a separate schema file.
`peprs` turns the models into an [eido schema](/peprs/howto-write-schema/) and validates the project against it.

!!! info "Requirements"
    This works in Python only and needs Pydantic v2.

The examples use the [example project](/peprs/howto-load/#the-example-project).

## Validate samples

Describe one sample with a model, then pass the model to `validate_with_pydantic`:

```python
from typing import Optional

from pydantic import BaseModel

import peprs
from peprs.eido import validate_with_pydantic


class Sample(BaseModel):
    sample_name: str
    protocol: str
    file: str
    read_length: Optional[int] = None


project = peprs.Project("project_config.yaml")
validate_with_pydantic(project, sample_model=Sample)
```

Every sample is checked against `Sample`: fields without a default are required, and each value must have the field's type.
The function returns nothing when the project is valid.

## Handle validation errors

When a sample doesn't fit the model, `validate_with_pydantic` raises `EidoValidationError`. The example project has no `genome` attribute, so this model fails:

```python
from pydantic import BaseModel

import peprs
from peprs.eido import EidoValidationError, validate_with_pydantic


class SampleWithGenome(BaseModel):
    sample_name: str
    genome: str


project = peprs.Project("project_config.yaml")

try:
    validate_with_pydantic(project, sample_model=SampleWithGenome)
except EidoValidationError as e:
    print(e)
    print(e.errors_by_type["missing_required"])
```

```text
Validation failed with 2 error(s):
  - /properties/genome: Required column 'genome' is missing from sample table
  - "genome" is a required property (samples: frog_1, frog_2)
[{'path': '', 'message': '"genome" is a required property', 'sample_names': ['frog_1', 'frog_2']}]
```

The errors are the same as with an eido schema; see [Read the errors](/peprs/howto-validate-schema/#read-the-errors).

## Validate the project config

To check project-level attributes, describe the config with a second model and pass it as `config_model`. With the `Sample` model from the first example:

```python
class ProjectConfig(BaseModel):
    pep_version: str
    description: str


validate_with_pydantic(project, sample_model=Sample, config_model=ProjectConfig)
```

You can pass `sample_model`, `config_model`, or both.

## Check that input files exist

Pydantic models only describe values: a `str` field accepts any path, even one that points nowhere.
To check the files themselves, list the attributes that hold file paths in two lists:

| List | Meaning | When a file is missing |
|---|---|---|
| `tangible` | The file is required. | Validation fails with `PathAttrNotFoundError`. |
| `files` | The attribute holds a file path, but the file is optional. | Validation passes; `peprs` prints a warning. |

The file check runs only after the model check passes.

### Required files: `tangible`

In the example project, the `file` paths don't exist, so this fails:

```python
from peprs.eido import PathAttrNotFoundError

try:
    validate_with_pydantic(project, sample_model=Sample, tangible=["file"])
except PathAttrNotFoundError as e:
    print(e)
```

```text
Missing 2 required file(s):
  - sample 'frog_1': attribute 'file' references missing file 'data/frog1_data.txt'
  - sample 'frog_2': attribute 'file' references missing file 'data/frog2_data.txt'
```

`e.missing_files` has the same information as a list of dicts with `sample_name`, `attribute`, and `path`.

### Optional files: `files`

Use `files` for attributes that point to files a sample may not have.
A common case is sequencing reads: every sample has a `read1` file, but only paired-end samples have a `read2` file.
In this sample table, `frog_2` is listed with a `read2` file that isn't there:

```csv title="sample_table.csv"
sample_name,read1,read2
frog_1,data/frog1_R1.fq,data/frog1_R2.fq
frog_2,data/frog2_R1.fq,data/frog2_R2.fq
```

The `read1` files must exist, so they go in `tangible`. The `read2` files are optional, so they go only in `files`:

```python
from typing import Optional

from pydantic import BaseModel

import peprs
from peprs.eido import validate_with_pydantic


class PairedSample(BaseModel):
    sample_name: str
    read1: str
    read2: Optional[str] = None


project = peprs.Project("project_config.yaml")
validate_with_pydantic(
    project,
    sample_model=PairedSample,
    tangible=["read1"],
    files=["read1", "read2"],
)
```

Validation passes, and `peprs` prints a warning on stderr for the missing optional file (shown here without its timestamp):

```text
WARN peprs_eido::validate: Optional file attribute points to non-existent file sample="frog_2" attribute="read2" path="data/frog2_R2.fq"
```

!!! warning "Relative file paths"
    Relative paths are resolved from the directory you run in, not from the config file.

## Reuse the models as a schema

`schema_from_pydantic` takes the same arguments and returns the schema as a dict instead of validating.
Save it to share the rules with people who use the CLI or another language:

```python
import yaml

from peprs.eido import schema_from_pydantic

schema = schema_from_pydantic(sample_model=Sample, tangible=["file"])

with open("schema.yaml", "w") as f:
    yaml.safe_dump(schema, f)
```

```bash
peprs validate project_config.yaml -s schema.yaml
```

## See also

- [How to validate with an eido schema](/peprs/howto-validate-schema/)
- [How to write an eido schema](/peprs/howto-write-schema/)
- [Pydantic models](https://docs.pydantic.dev/latest/concepts/models/)
