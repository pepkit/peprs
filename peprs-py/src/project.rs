use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::polars_bridge::PyDataFrame;
use pephub_client::api::Api;
use peprs_core::config::ProjectConfig;
use peprs_core::consts::DEFAULT_SAMPLE_TABLE_INDEX;
use peprs_core::project::Project;
use polars::io::SerReader;
use polars::prelude::JsonReader;
use polars::prelude::*;
use pyo3::exceptions::{PyDeprecationWarning, PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyType};
use pythonize::{depythonize, pythonize};
use serde_json::Value;
use std::io::Cursor;

use crate::config::PyConfig;
use crate::error::PeprsCoreError;
use crate::samples::{sample_to_pysample, PySample, PySamplesIter};
use crate::utils::anyvalue_to_pyobject;

///
/// Python-exposed PEP project, wrapping a [`Project`] from peprs-core.
///
#[pyclass(name = "Project", module = "peprs", subclass)]
pub struct PyProject {
    pub inner: Project,
}

/// What a pickled project holds: the config as JSON; the processed, raw and
/// subsample tables; the two index names; the config path; `typed`,
/// `expand_globs`, `mixed_columns` and `wrapped_columns`; and any attributes set from Python.
type ProjectState<'py> = (
    String,
    PyDataFrame,
    PyDataFrame,
    Option<Vec<PyDataFrame>>,
    String,
    Option<Vec<String>>,
    Option<PathBuf>,
    bool,
    bool,
    HashSet<String>,
    HashSet<String>,
    Option<Bound<'py, PyAny>>,
);

#[pymethods]
impl PyProject {
    ///
    /// Create a new Project from a YAML config or CSV file path.
    ///
    /// If `path` is neither a `.yaml`/`.yml` nor a `.csv`/`.tsv` file, it is treated as
    /// a PepHub registry path (e.g. `"namespace/name:tag"`) and loaded from
    /// PepHub. If that also fails, the original unsupported-format error is
    /// returned.
    ///
    /// # Arguments
    ///
    /// * `path` - Path to a `.yaml`/`.yml` config, a `.csv` or `.tsv` sample table, or a
    ///   PepHub registry path. Accepts a `str` or any `os.PathLike` (e.g.
    ///   `pathlib.Path`). Left out, the project is empty.
    /// * `typed` - Pass `False` to get the sample values peppy gives: cells stay
    ///   text (`"007"`, not `7`), blank cells are `""`, attributes a sample does
    ///   not have are left out, and single values are not wrapped in lists.
    /// * `expand_globs` - Expand `*` and `[` in derived paths to the matching
    ///   files. Keep this off for PEPs you do not trust.
    ///
    /// # Returns
    ///
    /// A new `PyProject`, or an error if the file format is unsupported and the
    /// path could not be loaded from PepHub.
    ///
    #[new]
    #[pyo3(signature = (path=None, amendments=None, sample_table_index=None, subsample_table_index=None, *, typed=true, expand_globs=false))]
    pub fn py_new(
        path: Option<PathBuf>,
        amendments: Option<Vec<String>>,
        sample_table_index: Option<String>,
        subsample_table_index: Option<Vec<String>>,
        typed: bool,
        expand_globs: bool,
    ) -> Result<Self, PeprsCoreError> {
        let Some(path) = path else {
            let inner = Project::from_dataframe(DataFrame::empty())
                .with_typed(typed)
                .with_expand_globs(expand_globs)
                .build()?;
            return Ok(PyProject { inner });
        };
        let path_str = path.to_string_lossy();
        let mut builder = if path_str.ends_with(".yaml") || path_str.ends_with(".yml") {
            Project::from_config(&path)
        } else if path_str.ends_with(".csv") || path_str.ends_with(".tsv") {
            Project::from_csv(&path)?
        } else {
            return load_from_pephub(&path_str, typed, expand_globs).map_err(|_| {
                PeprsCoreError::from(peprs_core::error::Error::InvalidFormat(
                    "Input file must be yaml, csv, tsv, or PEPhub path.".to_string(),
                ))
            });
        };

        if let Some(ref amendments) = amendments {
            builder = builder.with_amendments(amendments);
        }
        if let Some(sample_table_index) = sample_table_index {
            builder = builder.with_sample_table_index(sample_table_index);
        }
        if let Some(ref subsample_table_index) = subsample_table_index {
            builder = builder.with_subsample_table_index(subsample_table_index);
        }

        let inner = builder
            .with_typed(typed)
            .with_expand_globs(expand_globs)
            .build()?;
        Ok(PyProject { inner })
    }

    ///
    /// Create a Project from a Polars DataFrame.
    ///
    /// # Arguments
    ///
    /// * `df` - A Polars DataFrame with sample data.
    /// * `sample_table_index` - Optional column name for the sample index (default: `"sample_name"`).
    ///
    /// # Returns
    ///
    /// A new `PyProject`.
    ///
    #[classmethod]
    #[pyo3(signature = (df, sample_table_index=None))]
    pub fn from_polars(
        _cls: &Bound<'_, PyType>,
        df: PyDataFrame,
        sample_table_index: Option<String>,
    ) -> Result<Self, PeprsCoreError> {
        let sample_table_index =
            sample_table_index.unwrap_or(DEFAULT_SAMPLE_TABLE_INDEX.to_string());
        let inner = Project::from_dataframe(df.into())
            .with_sample_table_index(sample_table_index)
            .build()?;

        Ok(PyProject { inner })
    }

    ///
    /// Create a Project from a Pandas DataFrame.
    ///
    /// # Arguments
    ///
    /// * `df` - A Pandas DataFrame with sample data.
    /// * `sample_table_index` - Optional column name for the sample index (default: `"sample_name"`).
    ///
    /// # Returns
    ///
    /// A new `PyProject`.
    ///
    #[classmethod]
    #[pyo3(signature = (df, sample_table_index=None))]
    pub fn from_pandas(
        _cls: &Bound<'_, PyType>,
        df: &Bound<'_, PyAny>,
        sample_table_index: Option<String>,
        py: Python<'_>,
    ) -> Result<Self, PeprsCoreError> {
        let pl = py
            .import("polars")
            .map_err(|e| peprs_core::error::Error::InvalidFormat(e.to_string()))?;
        let polars_df: DataFrame = pl
            .call_method1("from_pandas", (df,))
            .map_err(|e| peprs_core::error::Error::InvalidFormat(e.to_string()))?
            .extract::<PyDataFrame>()
            .map_err(|e| peprs_core::error::Error::InvalidFormat(e.to_string()))?
            .0;

        let sample_table_index =
            sample_table_index.unwrap_or(DEFAULT_SAMPLE_TABLE_INDEX.to_string());
        let inner = Project::from_dataframe(polars_df)
            .with_sample_table_index(sample_table_index)
            .build()?;

        Ok(PyProject { inner })
    }

    ///
    /// Create a Project from a YAML file containing raw sample data.
    ///
    /// # Arguments
    ///
    /// * `yaml_file` - Path to a YAML file with sample records.
    /// * `sample_table_index` - Optional column name for the sample index.
    ///
    /// # Returns
    ///
    /// A new `PyProject`.
    ///
    #[classmethod]
    #[pyo3(signature = (yaml_file, sample_table_index=None))]
    pub fn from_sample_yaml(
        _cls: &Bound<'_, PyType>,
        yaml_file: String,
        sample_table_index: Option<String>,
    ) -> Result<Self, PeprsCoreError> {
        let mut builder = Project::from_sample_yaml(&yaml_file);
        if let Some(idx) = sample_table_index {
            builder = builder.with_sample_table_index(idx);
        }
        let inner = builder.build()?;
        Ok(PyProject { inner })
    }

    ///
    /// Create a Project from a Python dict with `config`, `samples`, and optional `subsamples` keys.
    ///
    /// # Arguments
    ///
    /// * `pep_dictionary` - A Python dict with keys `"config"`, `"samples"`, and optionally `"subsamples"`.
    /// * `typed` - See the constructor. Values keep the types they have in the dict either way.
    /// * `expand_globs` - See the constructor.
    ///
    /// # Returns
    ///
    /// A new instance of the class this is called on, so that a Python subclass
    /// gets its own type back.
    ///
    #[classmethod]
    #[pyo3(signature = (pep_dictionary, *, typed=true, expand_globs=false))]
    pub fn from_dict<'py>(
        cls: &Bound<'py, PyType>,
        pep_dictionary: &Bound<'py, PyDict>,
        typed: bool,
        expand_globs: bool,
    ) -> PyResult<Bound<'py, PyProject>> {
        // 1. Config
        let config_obj = pep_dictionary
            .get_item("config")?
            .ok_or_else(|| PyValueError::new_err("Missing 'config' key"))?;
        let config_value: Value =
            depythonize(&config_obj).map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
        let mut config: ProjectConfig = serde_json::from_value(config_value.clone())
            .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
        config.raw = Some(config_value);

        // 2. Samples
        let samples_obj = pep_dictionary
            .get_item("samples")?
            .ok_or_else(|| PyValueError::new_err("Missing 'samples' key"))?;
        let mut mixed = HashSet::new();
        let samples_df = rows_to_dataframe(&samples_obj, &mut mixed)?;

        // 3. Subsamples
        let subsamples = match pep_dictionary.get_item("subsamples")? {
            Some(subs_list) if !subs_list.is_none() => {
                let mut dfs = Vec::new();
                for sub_item in subs_list.try_iter()? {
                    dfs.push(rows_to_dataframe(&sub_item?, &mut HashSet::new())?);
                }
                Some(dfs)
            }
            _ => None,
        };

        // 4. Build
        let mut inner = Project::from_memory(config, samples_df, subsamples)
            .with_typed(typed)
            .with_expand_globs(expand_globs)
            .build()
            .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
        inner.mixed_columns = mixed;
        let project = cls.call0()?.cast_into::<PyProject>()?;
        project.borrow_mut().inner = inner;
        Ok(project)
    }

    ///
    /// Create a Project from a PepHub registry path.
    ///
    /// # Arguments
    ///
    /// * `registry` - The PepHub registry path (e.g. `"namespace/name:tag"`).
    ///
    /// # Returns
    ///
    /// A new `PyProject` loaded from PepHub.
    ///
    #[classmethod]
    #[pyo3(signature = (registry))]
    pub fn from_pephub(_cls: &Bound<'_, PyType>, registry: String) -> Result<Self, PeprsCoreError> {
        load_from_pephub(&registry, true, false)
    }

    ///
    /// Convert the project to a Python dict.
    ///
    /// # Arguments
    ///
    /// * `raw` - If `true`, include raw config/samples/subsamples; otherwise processed samples only.
    /// * `by_sample` - If `true`, samples are a list of row-dicts; if `false`, a column-dict.
    ///
    /// # Returns
    ///
    /// A Python dict with `"config"`, `"samples"`, and optionally `"subsamples"` keys.
    ///
    #[pyo3(signature = (raw=false, by_sample=true))]
    pub fn to_dict(
        &self,
        py: Python<'_>,
        raw: Option<bool>,
        by_sample: Option<bool>,
    ) -> PyResult<HashMap<String, Py<PyAny>>> {
        let raw = raw.unwrap_or(false);
        let by_sample = by_sample.unwrap_or(true);

        let mut project_dict: HashMap<String, Py<PyAny>> = HashMap::new();

        if raw == true {
            // --- config ---
            let cfg_object: Option<Value> = match &self.inner.config {
                Some(config) => config.get_raw_config(None, None).clone(),
                None => None,
            };
            let cfg_py_object = pythonize(py, &cfg_object.unwrap_or_default())
                .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
            project_dict.insert("config".to_string(), cfg_py_object.unbind());

            // --- samples (via Python polars .to_dict) ---
            let py_df = PyDataFrame(self.inner.samples_raw.clone());
            let py_df_bound = py_df.into_pyobject(py)?;
            if by_sample && !self.inner.typed {
                let samples = untyped_rows(py, &self.inner, &self.inner.samples_raw)?;
                project_dict.insert("samples".to_string(), samples);
            } else if by_sample == true {
                let samples_dict = py_df_bound.call_method("to_dicts", (), None)?;
                project_dict.insert("samples".to_string(), samples_dict.unbind());
            } else {
                let kwargs = PyDict::new(py);
                kwargs.set_item("as_series", false)?;
                let samples_dict = py_df_bound.call_method("to_dict", (), Some(&kwargs))?;
                project_dict.insert("samples".to_string(), samples_dict.unbind());
            }

            // --- subsamples ---
            if let Some(ref sub_dfs) = self.inner.subsamples {
                let py_list = pyo3::types::PyList::empty(py);
                for sub_df in sub_dfs {
                    let py_sub_df = PyDataFrame(sub_df.clone());
                    let py_sub_df_bound = py_sub_df.into_pyobject(py)?;
                    if by_sample == true {
                        let sub_dict = py_sub_df_bound.call_method("to_dicts", (), None)?;
                        py_list.append(sub_dict)?;
                    } else {
                        let kwargs = PyDict::new(py);
                        kwargs.set_item("as_series", false)?;
                        let sub_dict = py_sub_df_bound.call_method("to_dict", (), Some(&kwargs))?;
                        py_list.append(sub_dict)?;
                    }
                }
                project_dict.insert("subsamples".to_string(), py_list.into_any().unbind());
            }

            Ok(project_dict)
        } else {
            // --- processed samples samples (via Python polars .to_dict) ---
            let py_df = PyDataFrame(self.inner.samples.clone());
            let py_df_bound = py_df.into_pyobject(py)?;

            if by_sample && !self.inner.typed {
                let samples = untyped_rows(py, &self.inner, &self.inner.samples)?;
                project_dict.insert("samples".to_string(), samples);
            } else if by_sample == true {
                let samples_dict = py_df_bound.call_method("to_dicts", (), None)?;
                project_dict.insert("samples".to_string(), samples_dict.unbind());
            } else {
                let kwargs = PyDict::new(py);
                kwargs.set_item("as_series", false)?;
                let samples_dict = py_df_bound.call_method("to_dict", (), Some(&kwargs))?;
                project_dict.insert("samples".to_string(), samples_dict.unbind());
            }

            Ok(project_dict)
        }
    }

    ///
    /// Return the samples as a Polars DataFrame.
    ///
    /// # Arguments
    ///
    /// * `raw` - If `true`, return raw (unprocessed) samples; otherwise processed.
    ///
    /// # Returns
    ///
    /// A Polars `DataFrame`.
    ///
    #[pyo3(signature = (raw=false))]
    pub fn to_polars(&self, raw: Option<bool>) -> PyResult<PyDataFrame> {
        let raw = raw.unwrap_or(false);
        match raw {
            true => Ok(PyDataFrame(self.inner.samples_raw.clone())),
            false => Ok(PyDataFrame(self.inner.samples.clone())),
        }
    }

    ///
    /// Return the samples as a Pandas DataFrame indexed by the sample-name column.
    ///
    /// The returned frame is indexed by the sample table index column (default
    /// `sample_name`) *without* dropping it, mirroring `peppy`'s sample table so
    /// that both `df["<col>"]` (column access) and `df.loc["<sample_name>"]`
    /// (row lookup by name) work. If the index column is absent, the frame keeps
    /// its default range index.
    ///
    /// # Arguments
    ///
    /// * `raw` - If `true`, return raw (unprocessed) samples; otherwise processed.
    ///
    /// # Returns
    ///
    /// A Pandas `DataFrame`.
    ///
    #[pyo3(signature = (raw=false))]
    pub fn to_pandas(&self, py: Python<'_>, raw: Option<bool>) -> PyResult<Py<PyAny>> {
        // to_pandas method doesn't exist in rust, we need first convert to Python polars object,
        // and then using Python method convert it to Pandas
        let df = self
            .to_polars(raw)?
            .into_pyobject(py)?
            .call_method0("to_pandas")?;
        set_pandas_index(
            py,
            &df,
            std::slice::from_ref(&self.inner.sample_table_index),
        )?;
        Ok(df.unbind())
    }

    ///
    /// Deprecated `peppy`-compatible alias for [`to_pandas`](Self::to_pandas).
    ///
    /// Returns the processed sample table as a Pandas DataFrame indexed by the
    /// sample-name column. Kept only for backwards compatibility with workflows
    /// written against `peppy.Project.sample_table`.
    ///
    /// **Deprecated:** emits a `DeprecationWarning` and will be removed in a
    /// future release. Use [`to_pandas`](Self::to_pandas) (or
    /// [`to_polars`](Self::to_polars)) instead.
    ///
    /// # Returns
    ///
    /// A Pandas `DataFrame`.
    ///
    #[getter]
    pub fn get_sample_table(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        warn_deprecated(
            py,
            "Project.sample_table is deprecated and will be removed in a future release; \
             use Project.to_pandas() instead.",
        )?;
        self.to_pandas(py, Some(false))
    }

    ///
    /// Return the project's flat subsample table as a Polars DataFrame.
    ///
    /// Concatenates the project's subsample tables (one per `subsample_table`
    /// entry in the config) vertically into a single frame. Returns `None` if
    /// the project defines no subsamples.
    ///
    /// # Returns
    ///
    /// A Polars `DataFrame`, or `None` if the project defines no subsamples.
    ///
    #[getter]
    pub fn get_subsample_table(&self) -> PyResult<Option<PyDataFrame>> {
        let dfs = match &self.inner.subsamples {
            Some(dfs) if !dfs.is_empty() => dfs,
            _ => return Ok(None),
        };

        let mut combined = dfs[0].clone();
        for df in &dfs[1..] {
            combined
                .vstack_mut(df)
                .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
        }

        Ok(Some(PyDataFrame(combined)))
    }

    ///
    /// Write processed samples to a YAML file.
    ///
    /// # Arguments
    ///
    /// * `path` - Destination file path.
    ///
    pub fn write_yaml(&mut self, path: PathBuf) -> PyResult<()> {
        self.inner
            .write_yaml(path)
            .map_err(|e| pyo3::exceptions::PyIOError::new_err(e.to_string()))
    }

    ///
    /// Write processed samples to a JSON file.
    ///
    /// # Arguments
    ///
    /// * `path` - Destination file path.
    ///
    pub fn write_json(&mut self, path: PathBuf) -> PyResult<()> {
        self.inner
            .write_json(path)
            .map_err(|e| pyo3::exceptions::PyIOError::new_err(e.to_string()))
    }

    ///
    /// Write processed samples to a CSV file.
    ///
    /// Falls back to Pandas export if the Polars CSV writer fails (e.g. list columns).
    ///
    /// # Arguments
    ///
    /// * `path` - Destination file path.
    /// * `py` - The Python GIL token.
    ///
    pub fn write_csv(&mut self, path: PathBuf, py: Python<'_>) -> PyResult<()> {
        match self.inner.write_csv(path.clone()) {
            Ok(()) => Ok(()),
            Err(_) => {
                let kwargs = PyDict::new(py);
                kwargs.set_item("index", false)?;
                let path_str = path.to_string_lossy().to_string();
                self.to_polars(Some(false))?
                    .into_pyobject(py)?
                    .call_method0("to_pandas")?
                    .call_method("to_csv", (path_str,), Some(&kwargs))?;
                Ok(())
            }
        }
    }

    ///
    /// Write the raw project (config, samples, subsamples) to disk.
    ///
    /// # Arguments
    ///
    /// * `path` - Destination path (folder or zip file).
    /// * `zipped` - If `true`, write as a zip archive; otherwise as a folder.
    ///
    #[pyo3(signature = (path, zipped=false))]
    pub fn write_raw(&mut self, path: PathBuf, zipped: bool) -> PyResult<()> {
        self.inner
            .write_raw(path, Some(zipped))
            .map_err(|e| pyo3::exceptions::PyIOError::new_err(e.to_string()))
    }

    ///
    /// Return processed samples as a YAML string.
    ///
    pub fn to_yaml_string(&self) -> PyResult<String> {
        self.inner
            .to_yaml_string()
            .map_err(|e| pyo3::exceptions::PyIOError::new_err(e.to_string()))
    }

    ///
    /// Return processed samples as a JSON string.
    ///
    pub fn to_json_string(&self) -> PyResult<String> {
        self.inner
            .to_json_string()
            .map_err(|e| pyo3::exceptions::PyIOError::new_err(e.to_string()))
    }

    ///
    /// Return processed samples as a CSV string.
    ///
    /// Falls back to Pandas export if the Polars CSV writer fails.
    ///
    /// # Arguments
    ///
    /// * `py` - The Python GIL token.
    ///
    pub fn to_csv_string(&self, py: Python<'_>) -> PyResult<String> {
        match self.inner.to_csv_string() {
            Ok(csv) => Ok(csv),
            Err(_) => {
                let kwargs = PyDict::new(py);
                kwargs.set_item("index", false)?;
                let csv_string = self
                    .to_polars(Some(false))?
                    .into_pyobject(py)?
                    .call_method0("to_pandas")?
                    .call_method("to_csv", (py.None(),), Some(&kwargs))?
                    .extract::<String>()?;
                Ok(csv_string)
            }
        }
    }

    ///
    /// Get the PEP version string.
    ///
    #[getter]
    pub fn get_pep_version(&self) -> PyResult<&str> {
        Ok(self.inner.get_pep_version())
    }

    ///
    /// Get the project description, or `None` if not set.
    ///
    #[getter]
    pub fn get_description(&self) -> PyResult<Option<String>> {
        Ok(self.inner.get_description())
    }

    ///
    /// Get the project name, or `None` if not set.
    ///
    #[getter]
    pub fn get_name(&self) -> PyResult<Option<String>> {
        Ok(self.inner.get_name())
    }

    ///
    /// Get the sample table index column name.
    ///
    #[getter]
    pub fn get_sample_name_colname(&self) -> &str {
        &self.inner.sample_table_index
    }

    ///
    /// Set the project description.
    ///
    /// # Arguments
    ///
    /// * `description` - The new description, or `None` to clear it.
    ///
    #[setter]
    pub fn set_description(&mut self, description: Option<String>) {
        self.inner.set_description(description);
    }

    ///
    /// Set the project name.
    ///
    /// # Arguments
    ///
    /// * `name` - The new name, or `None` to clear it.
    ///
    #[setter]
    pub fn set_name(&mut self, name: Option<String>) {
        self.inner.set_name(name);
    }

    ///
    /// Get the project config as a live, mutable mapping.
    ///
    /// Returns a [`Config`](crate::config::PyConfig) proxy backed by this
    /// project. Item assignment (`project.config["key"] = value`) mutates the
    /// project's config in place and persists across accesses. Call
    /// [`reprocess`](Self::reprocess) afterward to apply structural changes (e.g.
    /// sample modifiers) to the processed sample table.
    ///
    /// # Returns
    ///
    /// A `Config` mapping proxy.
    ///
    #[getter(config)]
    fn get_config(slf: Py<Self>, py: Python<'_>) -> PyResult<Py<PyConfig>> {
        Py::new(py, PyConfig { project: slf })
    }

    ///
    /// Replace the entire project config from a dict-like mapping.
    ///
    /// # Arguments
    ///
    /// * `value` - A dict (or `Config`) providing the new config.
    ///
    #[setter(config)]
    fn set_config(&mut self, py: Python<'_>, value: &Bound<'_, PyAny>) -> PyResult<()> {
        let json_val: Value = if let Ok(cfg) = value.cast::<PyConfig>() {
            cfg.borrow().snapshot(py)?
        } else {
            depythonize(value).map_err(|e| PyRuntimeError::new_err(e.to_string()))?
        };
        let mut new_config: ProjectConfig = serde_json::from_value(json_val.clone())
            .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
        new_config.raw = Some(json_val);
        self.inner.config = Some(new_config);
        Ok(())
    }

    ///
    /// Re-run sample processing from the current in-memory config and raw tables.
    ///
    /// Recomputes the processed sample table by re-applying the config's sample
    /// modifiers and subsample merge to the in-memory raw samples/subsamples.
    /// Does not read anything from disk. Call this after mutating `config` so the
    /// processed samples reflect the changes.
    ///
    pub fn reprocess(&mut self) -> Result<(), PeprsCoreError> {
        self.inner.reprocess()?;
        Ok(())
    }

    ///
    /// Add a new sample to the project's raw sample table.
    ///
    /// **Warning:** this method is unoptimized and errors can occur, so use with
    /// caution. It only updates the raw sample table; the processed sample table
    /// is left stale until you call [`reprocess`](Self::reprocess).
    ///
    /// # Arguments
    ///
    /// * `sample` - A dict (attribute name -> value) describing the new sample.
    ///
    /// Appends one row to the raw sample table. The processed sample table is
    /// left unchanged; call [`reprocess`](Self::reprocess) afterward to fold the
    /// new sample into the processed output.
    ///
    /// # Errors
    ///
    /// Raises `ValueError` if `sample` is not a mapping, and `RuntimeError` if
    /// its index value (e.g. `sample_name`) already exists in the raw table.
    ///
    pub fn add_sample(&mut self, sample: &Bound<'_, PyAny>) -> PyResult<()> {
        let value: Value = depythonize(sample).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.inner.add_sample(value).map_err(PeprsCoreError::from)?;
        Ok(())
    }

    ///
    /// Get a [`PySamplesIter`] over the project's processed samples.
    ///
    /// # Returns
    ///
    /// An iterator yielding each sample as a Python dict.
    ///
    #[getter(samples)]
    fn py_samples_iter(slf: Py<Self>, py: Python<'_>) -> PyResult<Py<PySamplesIter>> {
        Py::new(
            py,
            PySamplesIter {
                project: slf,
                index: 0,
            },
        )
    }

    ///
    /// Look up a single sample by name.
    ///
    /// # Arguments
    ///
    /// * `name` - The sample name to look up.
    ///
    /// # Returns
    ///
    /// A `Sample` object representing the matching sample, with dict-style
    /// access via `__getitem__` for column-name to value lookups.
    pub fn get_sample(&self, py: Python<'_>, name: &str) -> PyResult<PySample> {
        match self.inner.get_sample(name) {
            Ok(sample) => match sample {
                Some(s) => Ok(sample_to_pysample(py, &s)),
                None => Err(PyValueError::new_err(format!(
                    "Sample name: '{}' not found in sample table",
                    name
                ))),
            },
            Err(err) => Err(PyRuntimeError::new_err(err.to_string())),
        }
    }

    ///
    /// Look up multiple samples by name.
    ///
    /// # Arguments
    ///
    /// * `names` - A sample name (str) or list of sample names to look up.
    ///
    /// # Returns
    ///
    /// A list of `Sample` objects for the matching samples. Names not found
    /// in the sample table are silently skipped.
    ///
    /// # Examples
    ///
    /// ```python
    /// samples = project.get_samples(["frog_1", "frog_2"])
    /// sample = project.get_samples("frog_1")
    /// ```
    #[pyo3(signature = (names))]
    pub fn get_samples(&self, py: Python<'_>, names: Py<PyAny>) -> PyResult<Vec<PySample>> {
        let name_strings: Vec<String> = if let Ok(s) = names.extract::<String>(py) {
            vec![s]
        } else if let Ok(v) = names.extract::<Vec<String>>(py) {
            v
        } else {
            return Err(PyValueError::new_err(
                "names must be a string or list of strings",
            ));
        };
        let name_refs: Vec<&str> = name_strings.iter().map(|s| s.as_str()).collect();
        let samples = self
            .inner
            .get_samples(name_refs)
            .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
        Ok(samples.iter().map(|s| sample_to_pysample(py, s)).collect())
    }

    ///
    /// List the names of amendments defined in the PEP config.
    ///
    /// # Returns
    ///
    /// The available amendment names.
    ///
    /// # Errors
    ///
    /// Raises `ValueError` if the PEP defines no amendments.
    ///
    pub fn list_amendments(&self) -> Result<Vec<String>, PeprsCoreError> {
        Ok(self.inner.list_amendments()?)
    }

    ///
    /// Activate one or more amendments, reloading the project from its config.
    ///
    /// # Arguments
    ///
    /// * `amendments` - Amendment names to activate. list or String
    ///
    /// # Errors
    ///
    /// Raises `ValueError` if the PEP defines no amendments, was not loaded from
    /// a config file, or names an amendment that does not exist.
    ///
    pub fn activate_amendments(&mut self, py: Python<'_>, amendments: Py<PyAny>) -> PyResult<()> {
        let amendments_list: Vec<String> = if let Ok(s) = amendments.extract::<String>(py) {
            vec![s]
        } else if let Ok(v) = amendments.extract::<Vec<String>>(py) {
            v
        } else {
            return Err(PyValueError::new_err(
                "names must be a string or list of strings",
            ));
        };
        self.inner
            .activate_amendments(&amendments_list)
            .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
        Ok(())
    }

    ///
    /// Deactivate all amendments, reloading the base project from its config.
    ///
    /// Reverts the project to its original, unamended state. If no amendment is
    /// active, this simply reloads the base project.
    ///
    /// # Errors
    ///
    /// Raises `RuntimeError` if the project was not loaded from a config file.
    ///
    pub fn deactivate_amendments(&mut self) -> PyResult<()> {
        self.inner
            .deactivate_amendments()
            .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
        Ok(())
    }

    ///
    /// Returns a boolean value if project sample table is the same.
    /// This function DOES NOT check if configs are the same
    ///
    fn __eq__(&self, other: &Self) -> bool {
        self.inner == other.inner
    }

    /// Lets `pickle` and `copy` work, for subclasses too.
    fn __getstate__<'py>(slf: &Bound<'py, Self>) -> PyResult<ProjectState<'py>> {
        let project = &slf.borrow().inner;
        let tables = project.subsamples.as_ref();
        Ok((
            serde_json::to_string(&project.config)
                .map_err(|e| PyRuntimeError::new_err(e.to_string()))?,
            PyDataFrame(project.samples.clone()),
            PyDataFrame(project.samples_raw.clone()),
            tables.map(|tables| tables.iter().cloned().map(PyDataFrame).collect()),
            project.sample_table_index.clone(),
            project.subsample_table_index.clone(),
            project.config_path.clone(),
            project.typed,
            project.expand_globs,
            project.mixed_columns.clone(),
            project.wrapped_columns.clone(),
            slf.getattr("__dict__").ok(),
        ))
    }

    /// Fill the empty project that `pickle` and `copy` start from.
    fn __setstate__(slf: &Bound<'_, Self>, state: ProjectState<'_>) -> PyResult<()> {
        let (
            config,
            samples,
            samples_raw,
            subsamples,
            sample_table_index,
            subsample_table_index,
            config_path,
            typed,
            expand_globs,
            mixed_columns,
            wrapped_columns,
            attributes,
        ) = state;
        let project = &mut slf.borrow_mut().inner;
        project.config =
            serde_json::from_str(&config).map_err(|e| PyValueError::new_err(e.to_string()))?;
        project.samples = samples.into();
        project.samples_raw = samples_raw.into();
        project.subsamples =
            subsamples.map(|tables| tables.into_iter().map(DataFrame::from).collect());
        project.sample_table_index = sample_table_index;
        project.subsample_table_index = subsample_table_index;
        project.config_path = config_path;
        project.typed = typed;
        project.expand_globs = expand_globs;
        project.mixed_columns = mixed_columns;
        project.wrapped_columns = wrapped_columns;
        if let Some(attributes) = attributes {
            slf.getattr("__dict__")?
                .call_method1("update", (attributes,))?;
        }
        Ok(())
    }

    fn __repr__(&self) -> String {
        format!("{}", self.inner.samples)
    }

    ///
    /// Return the number of samples in the PEP.
    ///
    fn __len__(&self) -> PyResult<usize> {
        Ok(self.inner.len())
    }

    ///
    /// Return the number of samples in the PEP.
    ///
    fn len(&self) -> PyResult<usize> {
        Ok(self.inner.len())
    }
}

/// Build a DataFrame from a list of row dicts (or a dict of columns), using every
/// row to find the column types. A column holding a list in some rows and a single
/// value in others becomes a list column.
fn rows_to_dataframe(
    rows: &Bound<'_, PyAny>,
    mixed_columns: &mut HashSet<String>,
) -> PyResult<DataFrame> {
    let py = rows.py();
    let mut table = rows.clone();
    if let Ok(row_list) = rows.cast::<PyList>() {
        let mut list_columns = HashSet::new();
        for row in row_list.iter() {
            for (key, value) in row.cast::<PyDict>()?.iter() {
                if value.is_instance_of::<PyList>() {
                    list_columns.insert(key.extract::<String>()?);
                }
            }
        }
        if !list_columns.is_empty() {
            let wrapped = PyList::empty(py);
            for row in row_list.iter() {
                let row = row.cast::<PyDict>()?.copy()?;
                for column in &list_columns {
                    if let Some(value) = row.get_item(column)? {
                        if !value.is_none() && !value.is_instance_of::<PyList>() {
                            row.set_item(column, PyList::new(py, [value])?)?;
                            mixed_columns.insert(column.clone());
                        }
                    }
                }
                wrapped.append(row)?;
            }
            table = wrapped.into_any();
        }
    }

    let kwargs = PyDict::new(py);
    kwargs.set_item("infer_schema_length", py.None())?;
    kwargs.set_item("strict", false)?;
    let df = py
        .import("polars")?
        .call_method("DataFrame", (table,), Some(&kwargs))?;
    Ok(df.extract::<PyDataFrame>()?.0)
}

/// The rows of `table` as dicts, for a project built with `typed=False`.
fn untyped_rows(py: Python<'_>, project: &Project, table: &DataFrame) -> PyResult<Py<PyAny>> {
    let rows = PyList::empty(py);
    for row in 0..table.height() {
        let sample = project
            .read_sample(table, row)
            .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
        let dict = PyDict::new(py);
        for name in table.get_column_names() {
            if let Some(value) = sample.get(name.as_str()) {
                dict.set_item(name.as_str(), anyvalue_to_pyobject(py, value))?;
            }
        }
        rows.append(dict)?;
    }
    Ok(rows.into_any().unbind())
}

///
/// Load a Project from a PepHub registry path.
///
/// Shared by [`PyProject::from_pephub`] and the `py_new` constructor (as a
/// fallback when the given path is not a local YAML/CSV file).
///
fn load_from_pephub(
    registry: &str,
    typed: bool,
    expand_globs: bool,
) -> Result<PyProject, PeprsCoreError> {
    let pephub = Api::new().map_err(|e| {
        peprs_core::error::Error::Processing(format!("Failed to create PepHub client: {}", e))
    })?;

    // Fetch the full project JSON (config + samples + subsamples)
    let raw = pephub.get_raw(registry).map_err(|e| {
        if e.status_code() == Some(404) {
            peprs_core::error::Error::Processing(
                "Project not found or user is unauthorized".to_string(),
            )
        } else {
            peprs_core::error::Error::Processing(format!("Failed to fetch from PepHub: {}", e))
        }
    })?;

    let raw_value: Value = serde_json::from_str(&raw).map_err(peprs_core::error::Error::Json)?;

    // 1. Config
    let config_value = raw_value
        .get("config")
        .ok_or_else(|| peprs_core::error::Error::invalid_format("Missing 'config' key"))?;
    let mut config: ProjectConfig =
        serde_json::from_value(config_value.clone()).map_err(peprs_core::error::Error::Json)?;
    config.raw = Some(config_value.clone());

    // 2. Samples
    let samples_obj = raw_value
        .get("samples") // TODO: change to samples
        .ok_or_else(|| peprs_core::error::Error::invalid_format("Missing 'sample_list' key"))?;
    let samples_bytes = samples_obj.to_string();
    let samples_df = JsonReader::new(Cursor::new(samples_bytes.as_bytes()))
        .finish()
        .map_err(peprs_core::error::Error::Polars)?;

    // 3. Subsamples
    let subsamples = match raw_value.get("subsamples") {
        // TODO: change to subsamples
        Some(Value::Array(subs_list)) => {
            let mut dfs = Vec::new();
            for sub_item in subs_list {
                let sub_bytes = sub_item.to_string();
                let sub_df = JsonReader::new(Cursor::new(sub_bytes.as_bytes()))
                    .finish()
                    .map_err(peprs_core::error::Error::Polars)?;
                dfs.push(sub_df);
            }
            Some(dfs)
        }
        Some(Value::Null) | None => None,
        _ => {
            return Err(
                peprs_core::error::Error::invalid_format("Invalid 'subsamples' format").into(),
            )
        }
    };

    // Build the project
    let inner = Project::from_memory(config, samples_df, subsamples)
        .with_typed(typed)
        .with_expand_globs(expand_globs)
        .build()?;
    Ok(PyProject { inner })
}

///
/// Emit a Python `DeprecationWarning` with the given message.
///
/// Used by the `peppy`-compatibility accessors (`sample_table`,
/// `subsample_table`) to steer callers toward the native `to_pandas` /
/// `to_polars` API before those accessors are removed.
///
fn warn_deprecated(py: Python<'_>, message: &str) -> PyResult<()> {
    let warnings = py.import("warnings")?;
    let kwargs = PyDict::new(py);
    kwargs.set_item("category", py.get_type::<PyDeprecationWarning>())?;
    kwargs.set_item("stacklevel", 2)?;
    warnings.call_method("warn", (message,), Some(&kwargs))?;
    Ok(())
}

///
/// Set `columns` as the index of a Pandas DataFrame, in place, keeping the
/// column(s) in the frame (peppy-compatible layout, i.e. `drop=False`).
///
/// This is a no-op unless every requested column is present in the frame, so it
/// safely degrades to the frame's default range index for tables that lack the
/// sample/subsample name column.
///
fn set_pandas_index(py: Python<'_>, df: &Bound<'_, PyAny>, columns: &[String]) -> PyResult<()> {
    if columns.is_empty() {
        return Ok(());
    }
    let existing: Vec<String> = df.getattr("columns")?.call_method0("tolist")?.extract()?;
    if columns.iter().all(|c| existing.contains(c)) {
        let kwargs = PyDict::new(py);
        kwargs.set_item("drop", false)?;
        kwargs.set_item("inplace", true)?;
        df.call_method("set_index", (columns.to_vec(),), Some(&kwargs))?;
    }
    Ok(())
}
