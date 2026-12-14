# Installation

`peprs` runs from Python, Rust, the command line, and JavaScript. Pick the one you need:

| Use peprs from | Install with |
|---|---|
| [Python](#python) | `uv pip install peprs` |
| [Rust](#rust) | `cargo add peprs` |
| [Command line](#command-line-tool) | `uv pip install peprs`, a prebuilt binary, or `cargo install peprs-cli` |
| [JavaScript / WebAssembly](#javascript--webassembly) | `npm install @databio/peprs` |

## Python

`peprs` is on [PyPI](https://pypi.org/project/peprs) and needs Python 3.10 or newer:

```bash
pip install peprs
```

or with [uv](https://docs.astral.sh/uv/):

```bash
uv pip install peprs
```

This also installs the `peprs` command-line tool. Samples come back as [Polars](https://pola.rs) dataframe; to use `project.to_pandas()`, install pandas separately:

```bash
pip install peprs pandas
```

### From source

Building from source needs the [Rust toolchain](https://rustup.rs) and [maturin](https://www.maturin.rs/):

```bash
git clone https://github.com/pepkit/peprs.git
cd peprs/peprs-py
maturin develop
uv pip install {path/to/maturin/output/file}
```

## Rust

`peprs` is on [crates.io](https://crates.io/crates/peprs). The `peprs` crate bundles the workspace crates behind feature flags:

| Feature | Crate | What it adds |
|---|---|---|
| `core` (default) | [`peprs-core`](https://crates.io/crates/peprs-core) | Load and manipulate PEP projects |
| `eido` | [`peprs-eido`](https://crates.io/crates/peprs-eido) | Validate projects against eido / JSON schemas |
| `pephub` | [`pephub-client`](https://crates.io/crates/pephub-client) | Fetch projects from PEPHub |

Add it with the features you need:

```bash
cargo add peprs --features eido,pephub
```

or in `Cargo.toml`:

```toml
[dependencies]
peprs = { version = "0.3", features = ["eido", "pephub"] }
```

You can also depend on a single crate, such as `cargo add peprs-core`. For the latest unreleased code, use the git repository:

```toml
[dependencies]
peprs = { git = "https://github.com/pepkit/peprs" }
```

API documentation is on [docs.rs](https://docs.rs/peprs).

## Command-line tool

The `peprs` command has `inspect`, `validate`, and `convert` subcommands, plus `client` to log in to and pull projects from PEPHub. Install it any of these ways:

### With Python

If you have Python, this is the simplest way:

```bash
pip install peprs
```

### Prebuilt binary

Binaries are published on [GitHub Releases](https://github.com/pepkit/peprs/releases/latest) for Linux (x86_64, arm64), macOS (x86_64, arm64), Windows (x86_64), and FreeBSD (x86_64).

With [`ubi`](https://github.com/houseabsolute/ubi), which picks the right archive for your platform and needs no Rust:

```bash
ubi --project pepkit/peprs --in ~/.local/bin
```

With [`cargo-binstall`](https://github.com/cargo-bins/cargo-binstall):

```bash
cargo binstall peprs-cli
```

Or download it by hand: get the archive for your platform, extract it, and put the `peprs` binary on your `PATH`. For example, on Linux x86_64:

```bash
curl -L https://github.com/pepkit/peprs/releases/latest/download/peprs-Linux-musl-x86_64.tar.gz \
  | tar xz -C ~/.local/bin/
```

### From source

```bash
cargo install peprs-cli
```

or from a clone of the repository:

```bash
cargo install --path peprs-cli
```

Check that it works:

```bash
peprs --help
```

## JavaScript / WebAssembly

The WebAssembly build is on [npm](https://www.npmjs.com/package/@databio/peprs):

```bash
npm install @databio/peprs
```

It is built for the web (`wasm-pack --target web`), so initialize the module once before using it:

```js
import init, { WasmProject, validate } from "@databio/peprs";

await init();
```

### From source

Building needs the Rust toolchain and [wasm-pack](https://rustwasm.github.io/wasm-pack/):

```bash
git clone https://github.com/pepkit/peprs.git
cd peprs
wasm-pack build --release --target web peprs-wasm
```

The package is written to `peprs-wasm/pkg/`.
