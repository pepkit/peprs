//! Passes Polars tables between Rust and Python.
//!
//! `pyo3-polars` does this too, but it turns on `polars-error/python`, which makes almost
//! all of Polars depend on pyo3. Every wheel build sets up pyo3 again, so Polars would be
//! recompiled each time instead of reused.

use std::mem::ManuallyDrop;

use polars::prelude::{DataFrame, IntoColumn, PolarsError, Series};
use polars_ffi::version_0::{export_series, import_series, SeriesExport};
use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;

/// A `DataFrame` that converts to and from a Python `polars.DataFrame`.
#[derive(Debug, Clone)]
pub struct PyDataFrame(pub DataFrame);

impl From<PyDataFrame> for DataFrame {
    fn from(value: PyDataFrame) -> Self {
        value.0
    }
}

fn polars_err(err: PolarsError) -> PyErr {
    PyRuntimeError::new_err(err.to_string())
}

fn series_from_python(ob: &Bound<'_, PyAny>) -> PyResult<Series> {
    let mut export = SeriesExport::empty();
    ob.getattr("_s")?
        .call_method1("_export", ((&raw mut export).addr(),))?;
    // SAFETY: Python's Polars has just filled `export` with a valid series.
    unsafe { import_series(export) }.map_err(polars_err)
}

impl<'a, 'py> FromPyObject<'a, 'py> for PyDataFrame {
    type Error = PyErr;

    fn extract(ob: Borrowed<'a, 'py, PyAny>) -> PyResult<Self> {
        let mut columns = Vec::new();
        for series in ob.call_method0("get_columns")?.try_iter()? {
            columns.push(series_from_python(&series?)?.into_column());
        }
        DataFrame::new_infer_height(columns)
            .map(PyDataFrame)
            .map_err(polars_err)
    }
}

impl<'py> IntoPyObject<'py> for PyDataFrame {
    type Target = PyAny;
    type Output = Bound<'py, PyAny>;
    type Error = PyErr;

    fn into_pyobject(self, py: Python<'py>) -> PyResult<Self::Output> {
        let polars = py.import("polars")?;
        let series_class = polars.getattr("Series")?;
        let mut columns = Vec::with_capacity(self.0.width());
        for column in self.0.columns() {
            // Python takes ownership of the exported series, so Rust must not drop it.
            let export = ManuallyDrop::new(export_series(column.as_materialized_series()));
            columns.push(series_class.call_method1("_import", ((&raw const export).addr(),))?);
        }
        polars.call_method1("DataFrame", (columns,))
    }
}
