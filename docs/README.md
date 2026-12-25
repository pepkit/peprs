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

## 🌶️ Why peprs?

1. **Your metadata lives outside your project data** Describe a project once in YAML + CSV; every tool and pipeline reads the same files instead of creating separate spreadsheets for each pipeline.
2. **Short tables, smart config.** Sample modifiers derive file paths, imply attributes, and merge subsample tables, so you don't have ever to hard-code paths in your CSV for each sample separately.
3. **Incorrect metadata is caught early.** Validate your Project metadata against an eido schema or a Pydantic model before running your pipeline: `peprs validate project_config.yaml -s schema.yaml`.
4. **Share projects through PEPHub.** Load any public project by its registry path: `peprs.Project("databio/example:default")`.
5. **It's fast.** Written in Rust on top of Polars, `peprs` processes millions of samples in seconds.
6. **Multilanguage** The same engine runs from Python, Rust, CLI, and JavaScript (WebAssembly), and gives you processed samples as Polars, Pandas dataframes, or other popular formats `project.to_polars()` or `project.to_pandas()`.

## ⚙️ Installation

Install the Python package (it also installs the `peprs` command):

```bash
uv pip install peprs
```

Full installation guide - **[⚙️ Installation guide](/peprs/installation/)**


## 🐍 Quick start

```python
import peprs

project = peprs.Project("databio/example:default")
print(project.to_polars())
```

1. **Install.** `uv pip install peprs` installs the Python package and the `peprs` command.
2. **Inspect.** `peprs inspect` prints the PEP version, the number of samples, and the view of sample table of a local project.
3. **Load.** `peprs.Project` takes a local `project_config.yaml` or a [PEPHub](https://pephub.databio.org) registry path.
4. **Use.** Your samples are now a DataFrame. To use `peprs` from Rust, the command line, or JavaScript, see the [installation guide](/peprs/installation/).

Next, the **[🧭 how-to guides](/peprs/howto-load/)** show how to load, convert, edit, and validate projects, and how to use `peprs` in Snakemake.


## Modules

`peprs` is split into several crates:

- **[peprs-core](https://github.com/pepkit/peprs/tree/main/peprs-core)**: the core library implementing the PEP specification. Create PEP objects and manipulate them.
- **[peprs-eido](https://github.com/pepkit/peprs/tree/main/peprs-eido)**: schema-based validation of PEPs against JSON schemas, with [eido](/eido/)-specific extensions (imports, tangible file checks).
- **[peprs-cli](https://github.com/pepkit/peprs/tree/main/peprs-cli)**: a command-line interface with `inspect`, `validate`, `convert`, and `client` (PEPHub) subcommands.
- **[peprs-py](https://github.com/pepkit/peprs/tree/main/peprs-py)**: Python bindings, exposing the `Project` class with Polars and Pandas DataFrame interoperability.
- **[peprs-wasm](https://github.com/pepkit/peprs/tree/main/peprs-wasm)**: WebAssembly bindings.
- **[pephub-client](https://github.com/pepkit/peprs/tree/main/pephub-client)**: a client for [PEPHub](https://pephub.databio.org) (work in progress).
