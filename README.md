<p align="center">
<img src="https://raw.githubusercontent.com/pepkit/peprs/refs/heads/main/docs/img/peprs_logo.svg" alt="peprs" class="img-header"/>
</p>

<p align="center">
<a href="https://pep.databio.org"><img src="https://pepkit.github.io/img/PEP-compatible-green.svg" alt="PEP compatible"/></a>
<a href="https://crates.io/crates/peprs"><img src="https://img.shields.io/crates/v/peprs?logo=rust" alt="crates.io"/></a>
<a href="https://pypi.org/project/peprs"><img src="https://img.shields.io/pypi/v/peprs?logo=pypi&logoColor=white" alt="PyPI"/></a>
<a href="https://www.npmjs.com/package/@databio/peprs"><img src="https://img.shields.io/npm/v/@databio/peprs?logo=npm" alt="npm"/></a>
<a href="https://github.com/pepkit/peprs"><img src="https://img.shields.io/badge/source-github-354a75?logo=github" alt="GitHub source code"/></a>
</p>

<b>peprs</b> is a spicy 🌶️ library for managing biological sample metadata to enable reproducible and scalable bioinformatics.
Don't let sample metadata parsing bottleneck your pipelines!

## What is peprs?

`peprs` is a Rust implementation of the [PEP specification](https://pep.databio.org/spec/specification/) and its expanded ecosystem.
In short, PEP is a framework for managing biological sample metadata: you describe your project with a familiar **YAML + CSV** format,
and `peprs` loads it, applies sample modifiers and amendments, and gives you a ready-to-use table of samples.

PEP is a **community driven** effort to create a **fast**, **reliable**, **reusable**, and **scalable** library for handling biological sample metadata.
The PEP ecosystem is developed and maintained by the [Databio](https://databio.org) team.
`peprs` is a rewrite of [peppy](https://pep.databio.org/peppy/) and [pepr](https://github.com/pepkit/pepr) in Rust, for performance and reliability.

### 📦 Modules

`peprs` is split into several crates:

- **[peprs-core](https://github.com/pepkit/peprs/tree/main/peprs-core)**: the core library implementing the PEP specification. Create PEP objects and manipulate them.
- **[peprs-eido](https://github.com/pepkit/peprs/tree/main/peprs-eido)**: schema-based validation of PEPs against JSON schemas, with [eido](/eido/)-specific extensions (imports, tangible file checks).
- **[peprs-cli](https://github.com/pepkit/peprs/tree/main/peprs-cli)**: a command-line interface with `inspect`, `validate`, and `convert` subcommands.
- **[peprs-py](https://github.com/pepkit/peprs/tree/main/peprs-py)**: Python bindings, exposing the `Project` class with Polars and Pandas DataFrame interoperability.
- **[peprs-wasm](https://github.com/pepkit/peprs/tree/main/peprs-wasm)**: WebAssembly bindings.
- **[pephub-client](https://github.com/pepkit/peprs/tree/main/pephub-client)**: a client for [PEPHub](https://pephub.databio.org) (work in progress).

## 🌶️ Why peprs?

1. **Your metadata lives outside your project data** Describe a project once in YAML + CSV; every tool and pipeline reads the same files instead of creating separate spreadsheets for each pipeline.
2. **Short tables, smart config.** Sample modifiers derive file paths, imply attributes, and merge subsample tables, so you don't have ever to hard-code paths in your CSV for each sample separately.
3. **Incorrect metadata is caught early.** Validate your Project metadata against an eido schema or a Pydantic model before running your pipeline: `peprs validate project_config.yaml -s schema.yaml`.
4. **Share projects through PEPHub.** Load any public project by its registry path: `peprs.Project("databio/example:default")`.
5. **It's fast.** Written in Rust on top of Polars, `peprs` processes millions of samples in seconds.
6. **Multilanguage.** The same engine runs from Python, Rust, CLI, and JavaScript (WebAssembly), and gives you processed samples as Polars, Pandas dataframes, or other popular formats `project.to_polars()` or `project.to_pandas()`.


## ⚙️ Installation

Install the Python package (it also installs the `peprs` command):

```bash
uv pip install peprs
```

Full installation guide - **[⚙️ Installation guide](docs/installation.md)**


## 🐍 Quick start

> 💡 Ready-to-run example PEPs live in [`example-peps/`](example-peps/) and example eido schemas live in [`example_schemas/`](example_schemas/). The snippets below use placeholder paths -> swap in a file from those folders (paths or urls) to try them out.

### Load a project

```python
import peprs

# Load a PEP from a YAML config file
project = peprs.Project("path/to/project_config.yaml")
# or pull it straight from PEPHub
project = peprs.Project.from_pephub("databio/example:default")
```

### Inspect the project

```python
print(project.name)
print(project.description)
print(len(project))  # number of samples
```

### Work with samples

```python
# Look up a single sample by name
sample = project.get_sample("3-1_11102016")

# Iterate over samples
for sample in project.samples:
    print(sample)
```

### Convert to a DataFrame

```python
# Polars
df_pl = project.to_polars()
print(df_pl)

# Pandas
df_pd = project.to_pandas()
print(df_pd)
```

### Export the project to specific format

```python
project.write_csv("output.csv")
project.write_yaml("output.yaml")
project.write_json("output.json")
```

### ✅ Validate a project with a Pydantic model

Define the expected shape of your project as a [Pydantic](https://docs.pydantic.dev/) model and let `peprs` validate against it:

```python
import peprs
from peprs.eido import validate_with_pydantic
from pydantic import BaseModel

# Describe the attributes every sample must have
class Sample(BaseModel):
    sample_name: str
    protocol: str
    file: str

project = peprs.Project("path/to/project_config.yaml")

# Raises EidoValidationError if any sample doesn't match the model
try:
    validate_with_pydantic(project, sample_model=Sample)
    print("Project is valid! 🎉")
except Exception as e:
    print(f"{e}")
```

### ✅ Validate a project with a YAML schema

You can also validate against an [eido](https://pep.databio.org/eido/)-style schema stored as a YAML file. The schema describes the attributes each sample must have and which ones are required — see [`example_schemas/sample_schema.yaml`](example_schemas/sample_schema.yaml) for a ready-to-use example.

Point `validate_project` at the schema file:

```python
import peprs
from peprs.eido import validate_project

project = peprs.Project("path/to/project_config.yaml")

# Raises EidoValidationError if any sample doesn't match the schema
try:
    validate_project(project, schema="example_schemas/sample_schema.yaml")
    print("Project is valid! 🎉")
except Exception as e:
    print(f"{e}")
```

For more, see the **[🧭 how-to guides](https://pep.databio.org/peprs/howto-load/)**: loading, converting, editing, and validating projects in Python, Rust, JavaScript, and the CLI, and using `peprs` in Snakemake.

## 🔧 Environment Variables

| Variable | Default | Description |
|---|---|---|
| `PH_HOME` | `~/.pephubclient/` | Directory where the PEPHub auth cache (`jwt.toml`) is stored. |
| `PEPHUB_BASE_URL` | `https://pephub-api.databio.org` | Overrides the PEPHub API endpoint used for login and `Project.from_pephub(...)`. |

## 🖥️ CLI examples

Once the `peprs` CLI is installed (see the [installation guide](docs/installation.md)), you can work with PEPs straight from the terminal.

### Inspect a PEP

Print a summary of a project and its samples:

```bash
peprs inspect path/to/project_config.yaml
```

Inspect a single sample by name:

```bash
peprs inspect path/to/project_config.yaml --sample-name 3-1_11102016
```

### Validate a PEP against a schema

Validate a project config against an eido schema file (YAML or JSON):

```bash
peprs validate path/to/project_config.yaml --schema example_schemas/sample_schema.yaml
```

### Log in to PEPHub

Authenticate so you can pull and push private projects. Running `login` with no arguments starts an interactive browser-based login:

```bash
peprs client login
```

Or register a token generated in your PEPHub account directly:

```bash
peprs client login --token <YOUR_PEPHUB_TOKEN>
```

## Benchmarks

Comparison of **peppy** (pure Python) vs **peprs** (Rust bindings). Averaged over 3 runs per sample size.

### Initialization Time (seconds)

| Library | 5 | 20 | 100 | 500 | 1,000 | 5,000 | 10,000 | 50,000 | 100,000 | 600,000 | 1,000,000 |
|---|---|---|---|---|---|---|---|---|---|---|---|
| peprs | 0.001 | 0.001 | 0.001 | 0.002 | 0.003 | 0.011 | 0.019 | 0.032 | 0.053 | 0.329 | 0.542 |
| peppy | 0.005 | 0.008 | 0.028 | 0.130 | 0.256 | 1.271 | 2.563 | 12.925 | 26.063 | 159.159 | 265.511 |
| **speedup** | **3x** | **6x** | **20x** | **55x** | **82x** | **120x** | **132x** | **398x** | **490x** | **484x** | **490x** |

### Validation Time (seconds)

| Library | 5 | 20 | 100 | 500 | 1,000 | 5,000 | 10,000 | 50,000 | 100,000 | 600,000 | 1,000,000 |
|---|---|---|---|---|---|---|---|---|---|---|---|
| peprs | 0.000 | 0.000 | 0.000 | 0.002 | 0.003 | 0.017 | 0.034 | 0.177 | 0.337 | 2.883 | 5.131 |
| peppy | 0.001 | 0.001 | 0.003 | 0.015 | 0.029 | 0.147 | 0.298 | 1.501 | 2.986 | 18.976 | 32.770 |
| **speedup** | **4x** | **5x** | **8x** | **9x** | **9x** | **9x** | **9x** | **8x** | **9x** | **7x** | **6x** |


## 🧪 Documentation testing

Preview the docs locally (config: `mkdocs.yml`):

```bash
uvx zensical serve
```

Open http://127.0.0.1:8000/peprs/. Links to other pep.databio.org sites (`/spec/`, `/eido/`) don't work locally.


## 🚀 Afterword

We are looking forward to integrating this project with WDL, Snakemake, and Nextflow. All contributions are welcome. Please open an issue or submit a pull request.