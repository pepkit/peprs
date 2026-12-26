# How to write an eido schema

An eido schema describes what a tool needs from a PEP: which sample and project attributes are required, what type each one has, and which attributes point to files.
Schemas are YAML (or JSON) files written in the [JSON Schema](https://json-schema.org/understanding-json-schema) vocabulary, plus a few keys added by [eido](/eido/).
If you develop a PEP-compatible tool, ship a schema with it so users can [validate](/peprs/howto-validate-schema/) their projects before running it.

## The smallest useful schema

A PEP has samples and a project config, and the schema mirrors that. Sample attributes go under `properties.samples.items`:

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

This schema says that every sample must have a `sample_name` and a `genome`, and that `protocol`, if present, is a string.
The [example project](/peprs/howto-load/#the-example-project) has no `genome` column, so it fails this schema.

## Restrict values

Any JSON Schema keyword works inside a sample's `properties`. For example, `enum` limits a value to a fixed list, and `pattern` to a regular expression:

```yaml
properties:
  samples:
    type: array
    items:
      type: object
      properties:
        protocol:
          type: string
          enum: ["RNA-seq", "ATAC-seq"]
        sample_name:
          type: string
          pattern: "^\\S+$"   # no whitespace
```

An attribute can hold several values when the PEP uses [subsample tables](/spec/howto-multi-value-attributes/).
To accept either one value or a list of values, use `anyOf`:

```yaml
read1:
  anyOf:
    - type: string
    - type: array
      items:
        type: string
```

## Require project attributes

Project-level attributes, the keys in `project_config.yaml`, go in the top-level `properties` and `required`, next to `samples`:

```yaml
properties:
  description:
    type: string
  genome_build:
    type: string
    enum: ["hg38", "mm39"]
  samples:
    type: array
required:
  - genome_build
  - samples
```

## Reuse another schema with `imports`

`imports` lists schemas that a project must also pass. Each entry is a URL or a path relative to the schema file.
A common start is the base PEP schema, which checks that the project is a valid PEP:

```yaml
description: Samples for my pipeline
imports:
  - https://schema.databio.org/pep/2.1.0.yaml
properties:
  samples:
    type: array
    items:
      type: object
      properties:
        genome:
          type: string
      required:
        - genome
```

You can also split your own schemas, for example a `base.yaml` shared by several tools, and import it from each tool's schema.

## Mark attributes that point to files

JSON Schema only checks values, not whether files exist. eido adds two lists for that, next to `properties` under `samples.items`:

- `tangible`: attributes that must point to existing files. `validate_input_files()` fails if a file is missing.
- `files`: attributes that point to files that don't have to exist, such as `read2` for single-end samples. A missing file is not an error; `peprs` prints a warning. This check runs only when `tangible` lists at least one attribute.

```yaml
properties:
  samples:
    type: array
    items:
      type: object
      properties:
        read1:
          type: string
        read2:
          type: string
      required:
        - read1
      tangible:
        - read1
      files:
        - read1
        - read2
```

You can also put the two lists at the top level of the schema. Then `validate_project()` and `peprs validate` check the files too, so validation fails on a computer that does not have them.

## Generate a schema from Pydantic models

If you already describe your data with [Pydantic](https://docs.pydantic.dev) models, `schema_from_pydantic` turns them into a schema dict:

```python
import yaml
from pydantic import BaseModel
from peprs.eido import schema_from_pydantic


class Sample(BaseModel):
    sample_name: str
    genome: str
    read1: str


schema = schema_from_pydantic(sample_model=Sample, tangible=["read1"])

with open("schema.yaml", "w") as f:
    yaml.safe_dump(schema, f)
```

The dict can be passed directly to the validation functions, or saved as YAML (as above, using [PyYAML](https://pypi.org/project/PyYAML/)) for the CLI and other tools.
See [How to validate with Pydantic](/peprs/howto-validate-pydantic/).

## Example schemas

- [Base PEP schema](https://schema.databio.org/pep/2.1.0.yaml): the minimal PEP requirements.
- [eido example schemas](/eido/example-schemas/): schemas from real tools.
- [Understanding JSON Schema](https://json-schema.org/understanding-json-schema): all the keywords you can use.

## Next step

[Validate a project with your schema](/peprs/howto-validate-schema/).
