pub mod config;
pub mod eido;
pub mod error;
mod polars_bridge;
pub mod project;
pub mod samples;
pub mod utils;

use pyo3::prelude::*;

use config::PyConfig;
use project::PyProject;
use samples::PySample;

/// CLI entry point callable from Python.
#[pyfunction]
fn _cli_main(py: Python<'_>) {
    let sys = py.import("sys").expect("failed to import sys");
    let argv: Vec<String> = sys
        .getattr("argv")
        .expect("failed to get sys.argv")
        .extract()
        .expect("failed to extract sys.argv");
    peprs_cli::run_with_args(argv);
}

/// A Python module implemented in Rust.
#[pymodule]
fn peprs(m: &Bound<'_, PyModule>) -> PyResult<()> {
    init_tracing();
    m.add_class::<PyProject>()?;
    m.add_class::<PySample>()?;
    m.add_class::<PyConfig>()?;
    m.add_function(wrap_pyfunction!(_cli_main, m)?)?;
    register_const_keys(m)?;
    eido::register_eido_module(m)?;
    Ok(())
}

/// Expose the canonical PEP config keys from `peprs_core::consts` on the module
/// so `peprs.const` can re-export them (single source of truth for key names).
fn register_const_keys(m: &Bound<'_, PyModule>) -> PyResult<()> {
    use peprs_core::consts;
    m.add("PEP_VERSION_KEY", consts::PEP_VERSION_KEY)?;
    m.add("NAME_KEY", consts::NAME_KEY)?;
    m.add("DESCRIPTION_KEY", consts::DESCRIPTION_KEY)?;
    m.add("SAMPLE_TABLE_KEY", consts::SAMPLE_TABLE_KEY)?;
    m.add("SUBSAMPLE_TABLE_KEY", consts::SUBSAMPLE_TABLE_KEY)?;
    m.add("SAMPLE_TABLE_INDEX_KEY", consts::SAMPLE_TABLE_INDEX_KEY)?;
    m.add(
        "SUBSAMPLE_TABLE_INDEX_KEY",
        consts::SUBSAMPLE_TABLE_INDEX_KEY,
    )?;
    m.add("SAMPLE_MODIFIERS_KEY", consts::SAMPLE_MODIFIERS_KEY)?;
    m.add("PROJECT_MODIFIERS_KEY", consts::PROJECT_MODIFIERS_KEY)?;
    Ok(())
}

/// Install a stderr `tracing` subscriber so `warn!`/`info!` from peprs-core
/// reach Python users. No-op if a subscriber is already registered (safe to
/// call multiple times / alongside Rust consumers that set their own).
/// Verbosity is controlled via the `PEPRS_LOG` env var (e.g. `PEPRS_LOG=debug`);
/// default is `warn`.
fn init_tracing() {
    use tracing_subscriber::{fmt, EnvFilter};
    let filter = EnvFilter::try_from_env("PEPRS_LOG").unwrap_or_else(|_| EnvFilter::new("warn"));
    let _ = fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .try_init();
}
