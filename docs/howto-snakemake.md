# How to use peprs in Snakemake

[Snakemake](https://snakemake.readthedocs.io) reads PEPs natively: you point it at a project config, and every rule can use the samples.
With a schema, Snakemake also validates the project before the workflow starts.
Snakemake uses `peprs` to load and validate the PEP, so everything in these guides applies to the `pep` object in your Snakefile.

## Load a PEP

Add the `pepfile` directive at the top of your Snakefile:

```python title="Snakefile"
pepfile: "pep/project_config.yaml"
```

Snakemake loads the project and makes it available as the global variable `pep`, a [`peprs.Project`](/peprs/howto-load/).
The config's sample modifiers are already applied.

## Use the samples in rules

This workflow runs one job per sample of the [example project](/peprs/howto-load/#the-example-project), reading each sample's `file`:

```python title="Snakefile"
pepfile: "pep/project_config.yaml"

SAMPLES = [sample.sample_name for sample in pep.samples]


rule all:
    input:
        expand("results/{sample}.txt", sample=SAMPLES),


rule count_lines:
    input:
        lambda wildcards: pep.get_sample(wildcards.sample).file,
    output:
        "results/{sample}.txt",
    shell:
        "wc -l {input} > {output}"
```

1. `pep.samples` lists the processed samples, so `SAMPLES` holds every sample name.
2. `rule all` asks for one output file per sample.
3. In `count_lines`, an input function looks up the sample by its name from the wildcards and returns its `file` attribute.

Any sample attribute works the same way, for example in `params`:

```python
params:
    protocol=lambda wildcards: pep.get_sample(wildcards.sample).protocol,
```

If you prefer pandas, `pep.to_pandas()` returns the samples as a DataFrame indexed by sample name.

## Validate the PEP

Add `pepschema` with the path or URL of an [eido schema](/peprs/howto-write-schema/):

```python title="Snakefile"
pepfile: "pep/project_config.yaml"
pepschema: "schemas/pep_schema.yaml"
```

A relative schema path is relative to the Snakefile.
If the project doesn't fit the schema, Snakemake stops before running any job and shows the errors.
With `tangible` in the schema, missing input files stop the workflow too:

```yaml title="schemas/pep_schema.yaml"
description: Samples for this workflow
properties:
  samples:
    type: array
    items:
      type: object
      properties:
        sample_name:
          type: string
        file:
          type: string
      required:
        - sample_name
        - file
required:
  - samples
tangible:
  - file
```

```text
PathAttrNotFoundError in file "Snakefile", line 2:
Missing 1 required file(s):
  - sample 'frog_2': attribute 'file' references missing file 'data/frog2_data.txt'
```

## Use a PEP from PEPHub

`pepfile` also takes a [PEPHub](https://pephub.databio.org) registry path, so the workflow can run on a shared project without downloading it first:

```python title="Snakefile"
pepfile: "databio/example:default"


rule all:
    input:
        expand("results/{sample}.txt", sample=pep.to_pandas()["sample_name"]),


rule genome:
    output:
        "results/{sample}.txt",
    params:
        genome=lambda wildcards: pep.get_sample(wildcards.sample).genome,
    shell:
        "echo {params.genome} > {output}"
```

Private projects work after you [log in to PEPHub](/peprs/howto-pephub/).

## Keep sample metadata and workflow settings apart

A PEP describes the samples, so the same PEP can be used by other workflows and tools.
Settings of the analysis itself, such as thread counts or tool parameters, belong in a regular Snakemake [config file](https://snakemake.readthedocs.io/en/stable/snakefiles/configuration.html) (`configfile:`), next to the `pepfile`.

## See also

- [Snakemake docs: Configuring scientific experiments via PEPs](https://snakemake.readthedocs.io/en/stable/snakefiles/configuration.html#configuring-scientific-experiments-via-peps)
- [How to validate with an eido schema](/peprs/howto-validate-schema/)
