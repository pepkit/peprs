use std::collections::HashSet;
use std::fs::File;
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use polars::prelude::*;
use serde_json;
use serde_yaml;
use serde_yaml::Value as YValue;

use tracing::{info, warn};

use crate::config::{ImplyCondition, ProjectConfig, SubsampleTable};
use crate::consts::{self, DEFAULT_SAMPLE_TABLE_INDEX, DEFAULT_SUBSAMPLE_TABLE_INDEX};
use crate::error::Error;
use crate::sample::{Sample, SamplesIter};
#[cfg(feature = "zip")]
use crate::utils::write_raw_zip_parts;
use crate::utils::{
    build_derive_template_expr, cast_to_text, expand_glob, extract_template_columns,
    json_object_to_dataframe, json_to_lit, read_csv_file, resolve_csv_to_dataframe,
    resolve_yaml_to_dataframe, write_raw_folder_parts,
};
#[cfg(feature = "wdl")]
use crate::wdl::WdlInputParsingOptions;
#[cfg(feature = "wdl")]
use crate::wdl::get_inputs_from_wdl;
#[cfg(feature = "wdl")]
use serde_json::Value;

// Define the possible sources for a project
#[allow(clippy::large_enum_variant)]
enum ProjectSource {
    Path(PathBuf),
    CSV(PathBuf),
    SampleYAML(PathBuf),
    DataFrame(DataFrame),
    InMemory {
        config: ProjectConfig,
        samples: DataFrame,
        subsamples: Option<Vec<DataFrame>>,
    },
}

///
/// Builder for configuring and constructing a [`Project`].
///
pub struct ProjectBuilder {
    source: ProjectSource,
    amendments: Option<Vec<String>>,
    sample_table_index: Option<String>,
    subsample_table_index: Option<Vec<String>>,
    typed: bool,
    expand_globs: bool,
}

///
/// A loaded PEP project with processed samples and configuration.
///
pub struct Project {
    pub config: Option<ProjectConfig>,
    pub samples: DataFrame,
    pub samples_raw: DataFrame,
    pub subsamples: Option<Vec<DataFrame>>,
    pub sample_table_index: String,
    pub subsample_table_index: Option<Vec<String>>,

    /// Source config path, retained so amendments can be activated by rebuilding.
    pub config_path: Option<PathBuf>,

    /// See [`ProjectBuilder::with_typed`].
    pub typed: bool,
    /// See [`ProjectBuilder::with_expand_globs`].
    pub expand_globs: bool,

    /// Columns where a list of one item may stand for a single value, because a
    /// column that holds any list holds only lists. Untyped samples get the value.
    /// `mixed_columns` came in that way; the modifiers and subsamples made the others.
    pub mixed_columns: HashSet<String>,
    pub wrapped_columns: HashSet<String>,

    /// The sample names in each subsample table, for reading untyped samples.
    subsample_ids: OnceLock<Vec<HashSet<String>>>,
}

impl PartialEq for Project {
    fn eq(&self, other: &Self) -> bool {
        self.samples.equals_missing(&other.samples)
    }
}

impl ProjectBuilder {
    ///
    /// Specify a list of amendments to activate when building the project.
    ///
    /// # Arguments
    ///
    /// * `amendments` - Amendment names to activate.
    ///
    /// # Returns
    ///
    /// The builder with amendments set.
    ///
    pub fn with_amendments(mut self, amendments: &[String]) -> Self {
        self.amendments = Some(amendments.to_vec());
        self
    }

    ///
    /// Specify a custom sample table index column name.
    ///
    /// # Arguments
    ///
    /// * `index` - Column name to use as the sample table index.
    ///
    /// # Returns
    ///
    /// The builder with the custom index set.
    ///
    pub fn with_sample_table_index(mut self, index: String) -> Self {
        self.sample_table_index = Some(index);
        self
    }

    ///
    /// Specify a custom subsample table index column name.
    ///
    /// # Arguments
    ///
    /// * `index` - Column names to use as the subsample table index.
    ///
    /// # Returns
    ///
    /// The builder with the custom subsample index set.
    ///
    pub fn with_subsample_table_index(mut self, index: &[String]) -> Self {
        self.subsample_table_index = Some(index.to_vec());
        self
    }

    ///
    /// Choose whether columns get types. On by default.
    ///
    /// With `false`, sample values are the ones peppy gives: table cells stay
    /// text (`007` is not turned into `7`), blank cells are empty text, an
    /// attribute a sample does not have is left out of that sample, and only
    /// samples with subsample rows get lists from the subsample table.
    ///
    /// # Arguments
    ///
    /// * `typed` - Whether to infer column types.
    ///
    pub fn with_typed(mut self, typed: bool) -> Self {
        self.typed = typed;
        self
    }

    ///
    /// Choose whether `*` and `[` in derived paths are expanded to the files
    /// that match. Off by default.
    ///
    /// Keep this off for a PEP from someone you do not trust: a source such as
    /// `/etc/*` puts the names of files on this machine into the samples.
    ///
    /// # Arguments
    ///
    /// * `expand_globs` - Whether to expand wildcards.
    ///
    pub fn with_expand_globs(mut self, expand_globs: bool) -> Self {
        self.expand_globs = expand_globs;
        self
    }

    ///
    /// Construct the [`Project`] using the specified configuration.
    /// This is the final step that will perform file I/O and parsing.
    ///
    /// # Returns
    ///
    /// The fully constructed `Project`, or an error if loading/parsing fails.
    ///
    pub fn build(self) -> Result<Project, Error> {
        match self.source {
            ProjectSource::Path(path) => {
                let config = Project::load_project_config(&path, self.amendments.as_deref())?;
                let config_dir = path.parent().unwrap_or_else(|| Path::new("."));

                // honor the priority for sample_table_index:
                // 1. Value from builder (highest)
                // 2. Value from config file
                // 3. Default
                let final_index = self
                    .sample_table_index
                    .or(config.sample_table_index.clone())
                    .unwrap_or_else(|| DEFAULT_SAMPLE_TABLE_INDEX.to_string());

                let mut final_config = config;
                final_config.sample_table_index = Some(final_index);

                // honor the subsample_table_index from the builder, if provided
                if let Some(sub_idx) = self.subsample_table_index {
                    final_config.subsample_table_index = Some(sub_idx);
                }

                let mut project = Project::new_from_parsed_config(
                    final_config,
                    config_dir,
                    self.typed,
                    self.expand_globs,
                )?;
                // retain the config path so amendments can be (re)activated later
                project.config_path = Some(path);
                Ok(project)
            }
            ProjectSource::CSV(csv) => {
                let final_index = self
                    .sample_table_index
                    .unwrap_or_else(|| DEFAULT_SAMPLE_TABLE_INDEX.to_string());

                let names = std::slice::from_ref(&final_index);
                let df = resolve_csv_to_dataframe(&csv, self.typed, names)?;
                df.column(&final_index)?;

                Self {
                    source: ProjectSource::DataFrame(df),
                    amendments: None,
                    sample_table_index: Some(final_index),
                    subsample_table_index: self.subsample_table_index,
                    typed: self.typed,
                    expand_globs: self.expand_globs,
                }
                .build()
            }
            ProjectSource::SampleYAML(yaml_path) => {
                let final_index = self
                    .sample_table_index
                    .unwrap_or_else(|| DEFAULT_SAMPLE_TABLE_INDEX.to_string());

                let df = resolve_yaml_to_dataframe(&yaml_path)?;

                Self {
                    source: ProjectSource::DataFrame(df),
                    amendments: None,
                    sample_table_index: Some(final_index),
                    subsample_table_index: self.subsample_table_index,
                    typed: self.typed,
                    expand_globs: self.expand_globs,
                }
                .build()
            }
            ProjectSource::DataFrame(df) => {
                let index = self
                    .sample_table_index
                    .unwrap_or_else(|| DEFAULT_SAMPLE_TABLE_INDEX.to_string());

                let df = cast_to_text(df, &index)?;
                let mut new_config = ProjectConfig::default();
                new_config.raw = Some(serde_json::Value::Object(serde_json::Map::new()));

                Ok(Project {
                    config: Some(new_config),
                    samples: df.clone(),
                    samples_raw: df,
                    subsamples: None,
                    mixed_columns: HashSet::new(),
                    wrapped_columns: HashSet::new(),
                    subsample_ids: OnceLock::new(),
                    sample_table_index: index,
                    subsample_table_index: None,
                    config_path: None,
                    typed: self.typed,
                    expand_globs: self.expand_globs,
                })
            }
            ProjectSource::InMemory {
                mut config,
                samples,
                subsamples,
            } => {
                // honor the sample_table_index from the builder, if provided
                if let Some(idx) = self.sample_table_index {
                    config.sample_table_index = Some(idx);
                }
                // honor the subsample_table_index from the builder, if provided
                if let Some(sub_idx) = self.subsample_table_index {
                    config.subsample_table_index = Some(sub_idx);
                }
                // call the shared logic
                Project::finalize_project_creation(
                    config,
                    samples,
                    subsamples,
                    self.typed,
                    self.expand_globs,
                )
            }
        }
    }
}

impl Project {
    ///
    /// Create a project from a CSV file.
    ///
    /// # Arguments
    ///
    /// * `path` - Path to the CSV file.
    ///
    /// # Returns
    ///
    /// A [`ProjectBuilder`] preloaded with the CSV data.
    ///
    pub fn from_csv<P: AsRef<Path>>(path: P) -> Result<ProjectBuilder, Error> {
        Ok(ProjectBuilder {
            source: ProjectSource::CSV(path.as_ref().to_path_buf()),
            amendments: None,
            sample_table_index: None,
            subsample_table_index: None,
            typed: true,
            expand_globs: false,
        })
    }

    ///
    /// Create a project from a YAML file containing sample data.
    /// Unlike `from_config`, this expects the YAML to contain raw sample records
    /// (list-of-dicts or dict-of-lists), not a PEP project configuration.
    ///
    /// # Arguments
    ///
    /// * `path` - Path to the YAML sample file.
    ///
    /// # Returns
    ///
    /// A [`ProjectBuilder`] targeting the given YAML sample file.
    ///
    pub fn from_sample_yaml<P: AsRef<Path>>(path: P) -> ProjectBuilder {
        ProjectBuilder {
            source: ProjectSource::SampleYAML(path.as_ref().to_path_buf()),
            amendments: None,
            sample_table_index: None,
            subsample_table_index: None,
            typed: true,
            expand_globs: false,
        }
    }

    ///
    /// Create a project from a YAML configuration file.
    /// The file is read upon calling `.build()`.
    ///
    /// # Arguments
    ///
    /// * `path` - Path to the YAML config file.
    ///
    /// # Returns
    ///
    /// A [`ProjectBuilder`] targeting the given config path.
    ///
    pub fn from_config<P: AsRef<Path>>(path: P) -> ProjectBuilder {
        ProjectBuilder {
            source: ProjectSource::Path(path.as_ref().to_path_buf()),
            amendments: None,
            sample_table_index: None,
            subsample_table_index: None,
            typed: true,
            expand_globs: false,
        }
    }

    ///
    /// Create a project from an in-memory Polars DataFrame.
    ///
    /// # Arguments
    ///
    /// * `df` - The DataFrame containing sample data.
    ///
    /// # Returns
    ///
    /// A [`ProjectBuilder`] wrapping the given DataFrame.
    ///
    pub fn from_dataframe(df: DataFrame) -> ProjectBuilder {
        ProjectBuilder {
            source: ProjectSource::DataFrame(df),
            amendments: None,
            sample_table_index: None,
            subsample_table_index: None,
            typed: true,
            expand_globs: false,
        }
    }

    ///
    /// Create a project from in-memory config and samples DataFrame.
    ///
    /// # Arguments
    ///
    /// * `config` - The project configuration.
    /// * `samples` - The samples DataFrame.
    ///
    /// # Returns
    ///
    /// A [`ProjectBuilder`] wrapping the given config and samples.
    ///
    pub fn from_memory(
        config: ProjectConfig,
        samples: DataFrame,
        subsamples: Option<Vec<DataFrame>>,
    ) -> ProjectBuilder {
        ProjectBuilder {
            source: ProjectSource::InMemory {
                config,
                samples,
                subsamples,
            },
            amendments: None,
            sample_table_index: None,
            subsample_table_index: None,
            typed: true,
            expand_globs: false,
        }
    }

    ///
    /// Get the PEP version from the config, or the default version.
    ///
    /// # Returns
    ///
    /// The PEP version string.
    ///
    pub fn get_pep_version(&self) -> &str {
        self.config
            .as_ref()
            .map_or(consts::DEFAULT_PEP_VERSION, |cfg| &cfg.pep_version)
    }

    ///
    /// Get the project description from the config, if set.
    ///
    /// # Returns
    ///
    /// The description string, or `None` if not set.
    ///
    pub fn get_description(&self) -> Option<String> {
        self.config
            .as_ref()
            .map_or(None, |cfg| cfg.description.clone())
    }

    ///
    /// Get the project name from the config, if set.
    ///
    /// # Returns
    ///
    /// The project name, or `None` if not set.
    ///
    pub fn get_name(&self) -> Option<String> {
        self.config.as_ref().map_or(None, |cfg| cfg.name.clone())
    }

    ///
    /// Set the project description in the config.
    ///
    /// # Arguments
    ///
    /// * `description` - The new description, or `None` to clear it.
    ///
    pub fn set_description(&mut self, description: Option<String>) {
        if let Some(ref mut cfg) = self.config {
            cfg.description = description;
        }
    }

    ///
    /// Set the project name in the config.
    ///
    /// # Arguments
    ///
    /// * `name` - The new name, or `None` to clear it.
    ///
    pub fn set_name(&mut self, name: Option<String>) {
        if let Some(ref mut cfg) = self.config {
            cfg.name = name;
        }
    }

    ///
    /// Get the number of samples in the project.
    ///
    /// # Returns
    ///
    /// The sample count.
    ///
    pub fn len(&self) -> usize {
        self.samples.height()
    }

    ///
    /// Check if the project contains no samples.
    ///
    /// # Returns
    ///
    /// `true` if the project has zero samples.
    ///
    pub fn is_empty(&self) -> bool {
        self.samples.height() == 0
    }

    ///
    /// Retrieve a sample by its sample name.
    ///
    /// # Arguments
    ///
    /// * `name` - The sample name to look up.
    ///
    /// # Returns
    ///
    /// `Some(Sample)` if found, `None` if no match. Duplicates are merged.
    ///
    pub fn get_sample<'a>(&'a self, name: &str) -> PolarsResult<Option<Sample<'a>>> {
        let mask = self
            .samples
            .column(&self.sample_table_index)?
            .as_materialized_series()
            .equal(name)?;

        let idx: Vec<usize> = mask
            .iter()
            .enumerate()
            .filter_map(|(i, v)| (v == Some(true)).then_some(i))
            .collect();

        match idx.len() {
            0 => Ok(None), // No samples found
            1 => Ok(Some(self.read_sample(&self.samples, idx[0])?)),
            _ => Ok(Some(
                self.untyped(Sample::from_df_duplicated_rows(&self.samples, idx)?),
            )),
        }
    }

    ///
    /// Read one row of [`samples`](Self::samples) or [`samples_raw`](Self::samples_raw)
    /// as a sample.
    ///
    /// # Arguments
    ///
    /// * `table` - The table to read from.
    /// * `row` - Zero-based row number.
    ///
    pub fn read_sample<'a>(&self, table: &'a DataFrame, row: usize) -> PolarsResult<Sample<'a>> {
        Ok(self.untyped(Sample::from_dataframe_row(table, row)?))
    }

    /// Undo what a typed column forces on a sample, unless the project is typed:
    /// drop nulls, and turn a one-item list back into its value unless it came
    /// from subsample rows.
    fn untyped<'a>(&self, mut sample: Sample<'a>) -> Sample<'a> {
        if self.typed {
            return sample;
        }
        // the subsample tables that have rows for this sample
        let id = sample
            .get(&self.sample_table_index)
            .map(|id| id.str_value().into_owned());
        let tables: Vec<&DataFrame> = self
            .subsamples
            .iter()
            .flatten()
            .zip(self.subsample_ids())
            .filter(|(_, ids)| id.as_ref().is_some_and(|id| ids.contains(id)))
            .map(|(table, _)| table)
            .collect();
        let modifiers = self
            .config
            .as_ref()
            .and_then(|config| config.sample_modifiers.as_ref());
        let derived = modifiers.and_then(|modifiers| modifiers.derive.as_ref());
        let duplicated = modifiers.and_then(|modifiers| modifiers.duplicate.as_ref());
        let is_wrapped = |name: &String| {
            self.mixed_columns.contains(name)
                || self.wrapped_columns.contains(name)
                || duplicated.is_some_and(|pairs| {
                    pairs
                        .iter()
                        .any(|(old, new)| new == name && self.mixed_columns.contains(old))
                })
        };
        let from_subsamples = |name: &String| {
            !derived.is_some_and(|rule| rule.attributes.contains(name))
                && (name == DEFAULT_SUBSAMPLE_TABLE_INDEX
                    || tables.iter().any(|table| table.column(name).is_ok()))
        };

        for (name, value) in std::mem::take(&mut *sample) {
            let value = match value {
                AnyValue::List(items) if from_subsamples(&name) => {
                    AnyValue::List(items.drop_nulls())
                }
                AnyValue::List(items) if items.len() == 1 && is_wrapped(&name) => {
                    items.iter().next().unwrap().into_static()
                }
                other => other,
            };
            if value != AnyValue::Null {
                sample.insert(name, value);
            }
        }
        sample
    }

    ///
    /// Retrieve multiple samples by their sample names.
    ///
    /// # Arguments
    ///
    /// * `names` - The sample names to look up.
    ///
    /// # Returns
    ///
    /// A `Vec<Sample>` containing all samples found for the provided names.
    /// Names that do not match any sample are silently skipped and are not
    /// included in the returned vector.
    ///
    pub fn get_samples<'a>(&'a self, names: Vec<&str>) -> PolarsResult<Vec<Sample<'a>>> {
        let mut results = Vec::with_capacity(names.len());
        for name in names {
            if let Some(sample) = self.get_sample(name)? {
                results.push(sample);
            }
        }
        Ok(results)
    }

    ///
    /// Load and parse the project configuration from a YAML file.
    ///
    /// # Arguments
    ///
    /// * `path` - Path to the YAML config file.
    /// * `amendments` - Optional list of amendment names to activate.
    ///
    /// # Returns
    ///
    /// The parsed `ProjectConfig` with imports and amendments applied.
    ///
    pub fn load_project_config(
        path: impl AsRef<Path>,
        amendments: Option<&[String]>,
    ) -> Result<ProjectConfig, Error> {
        let path = path.as_ref();
        let config_file = File::open(path)?;
        let reader = BufReader::new(config_file);
        let raw_config: YValue = serde_yaml::from_reader(reader)?;
        let mut config: ProjectConfig = serde_yaml::from_value(raw_config.clone())?;
        config.raw = match serde_json::to_value(raw_config) {
            Ok(raw) => Some(raw),
            Err(_) => None,
        };

        // start the recursive parsing process, passing the parent dir for path resolution
        let parent_dir = path.parent().unwrap_or_else(|| Path::new(""));

        Self::parse_and_apply_project_modifiers(config, parent_dir, amendments)
    }

    ///
    /// List the names of amendments defined under `project_modifiers.amend` in
    /// the project's config.
    ///
    /// # Returns
    ///
    /// The available amendment names.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Config`] if the project defines no amendments.
    ///
    pub fn list_amendments(&self) -> Result<Vec<String>, Error> {
        let names: Vec<String> = self
            .config
            .as_ref()
            .and_then(|c| c.raw.as_ref())
            .and_then(|raw| raw.get(consts::PROJECT_MODIFIERS_KEY))
            .and_then(|pm| pm.get("amend"))
            .and_then(|amend| amend.as_object())
            .map(|obj| obj.keys().cloned().collect())
            .unwrap_or_default();

        if names.is_empty() {
            return Err(Error::config("This PEP does not define any amendments."));
        }
        Ok(names)
    }

    ///
    /// Activate one or more amendments, reloading the project from its config file.
    ///
    /// # Arguments
    ///
    /// * `amendments` - Amendment names to activate.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Config`] if the project defines no amendments or was not
    /// loaded from a config file, or [`Error::AmendmentNotFound`] if a requested
    /// amendment does not exist.
    ///
    pub fn activate_amendments(&mut self, amendments: &[String]) -> Result<(), Error> {
        // surface a clear error rather than silently ignoring unknown amendments
        self.list_amendments()?;

        let path = self.config_path.clone().ok_or_else(|| {
            Error::config("Amendments can only be activated for PEPs loaded from a config file.")
        })?;

        *self = Project::from_config(&path)
            .with_amendments(amendments)
            .with_typed(self.typed)
            .with_expand_globs(self.expand_globs)
            .build()?;
        Ok(())
    }

    /// Deactivate all amendments, reloading the base project from its config file.
    ///
    /// Reverts the project to its original, unamended state by reloading from the
    /// config file with no amendments applied. If no amendment is active this is a
    /// harmless no-op that simply reloads the base project.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Config`] if the project was not loaded from a config file.
    ///
    pub fn deactivate_amendments(&mut self) -> Result<(), Error> {
        let path = self.config_path.clone().ok_or_else(|| {
            Error::config("Amendments can only be deactivated for PEPs loaded from a config file.")
        })?;

        *self = Project::from_config(&path)
            .with_typed(self.typed)
            .with_expand_globs(self.expand_globs)
            .build()?;
        Ok(())
    }

    ///
    /// Write processed samples to a JSON file.
    ///
    /// # Arguments
    ///
    /// * `path` - Destination file path.
    ///
    pub fn write_json<P: AsRef<Path>>(&mut self, path: P) -> Result<(), Error> {
        let file = File::create(path.as_ref())?;

        info!("Converting project to JSON file");
        if self.samples.height() > 100000 {
            warn!(
                "Project has more than 100K samples; conversion may take a while. Please be patient."
            );
        }

        JsonWriter::new(file)
            .with_json_format(JsonFormat::Json)
            .finish(&mut self.samples)?;

        info!(
            path = %path.as_ref().display(),
            "Project converted to JSON successfully"
        );
        Ok(())
    }

    ///
    /// Write processed samples to a YAML file.
    ///
    /// # Arguments
    ///
    /// * `path` - Destination file path.
    ///
    pub fn write_yaml<P: AsRef<Path>>(&mut self, path: P) -> Result<(), Error> {
        info!("Converting project to YAML file");
        if self.samples.height() > 100000 {
            warn!(
                "Project has more than 100K samples; conversion may take a while. Please be patient."
            );
        }

        let mut json_buf = Vec::new();
        JsonWriter::new(&mut json_buf)
            .with_json_format(JsonFormat::Json)
            .finish(&mut self.samples)?;

        let value: serde_json::Value = serde_json::from_slice(&json_buf)?;

        let file = File::create(path.as_ref())?;
        serde_yaml::to_writer(file, &value)?;

        info!(
            path = %path.as_ref().display(),
            "Project converted to YAML successfully"
        );
        Ok(())
    }

    ///
    /// Write processed samples to a CSV file.
    ///
    /// # Arguments
    ///
    /// * `path` - Destination file path.
    ///
    pub fn write_csv<P: AsRef<Path>>(&mut self, path: P) -> Result<(), Error> {
        let mut file = File::create(path.as_ref())?;

        CsvWriter::new(&mut file)
            .include_header(true)
            .with_separator(b',')
            .finish(&mut self.samples)?;

        info!(
            path = %path.as_ref().display(),
            "Project written to CSV successfully"
        );
        Ok(())
    }

    ///
    /// Write raw project data to a folder or zip archive.
    ///
    /// # Arguments
    ///
    /// * `path` - Destination path.
    /// * `zipped` - If `Some(true)`, write as a zip archive; otherwise as a folder.
    ///
    pub fn write_raw<P: AsRef<Path>>(
        &mut self,
        path: P,
        zipped: Option<bool>,
    ) -> Result<(), Error> {
        let zipped = zipped.unwrap_or(false);

        match zipped {
            #[cfg(feature = "zip")]
            true => self.write_raw_zip(path),
            #[cfg(not(feature = "zip"))]
            true => Err(Error::Processing("zip feature not enabled".to_string())),
            false => self.write_raw_folder(path),
        }
    }

    ///
    /// Write raw project (config, samples, subsamples) to a folder.
    ///
    /// # Arguments
    ///
    /// * `path` - Destination folder path (created if missing).
    ///
    pub fn write_raw_folder<P: AsRef<Path>>(&mut self, path: P) -> Result<(), Error> {
        write_raw_folder_parts(
            path,
            self.config.as_ref(),
            &mut self.samples_raw,
            self.subsamples.as_deref_mut(),
        )
    }

    ///
    /// Write raw project (config, samples, subsamples) to a zip archive.
    ///
    /// # Arguments
    ///
    /// * `path` - Destination zip file path.
    ///
    #[cfg(feature = "zip")]
    pub fn write_raw_zip<P: AsRef<Path>>(&mut self, path: P) -> Result<(), Error> {
        write_raw_zip_parts(
            path,
            self.config.as_ref(),
            &mut self.samples_raw,
            self.subsamples.as_deref_mut(),
        )
    }

    ///
    /// Write the raw project config as a JSON file into the given directory.
    ///
    /// # Arguments
    ///
    /// * `path` - Directory to write `project_config.json` into.
    ///
    pub fn write_config_json<P: AsRef<Path>>(&mut self, path: P) -> Result<(), Error> {
        if let Some(ref config) = self.config {
            if let Some(ref raw) = config.raw {
                let file_path = path.as_ref().join("project_config.json");
                let json = serde_json::to_string_pretty(raw)?;
                let mut file = File::create(file_path)?;
                file.write_all(json.as_bytes())?;
            }
        }
        Ok(())
    }

    ///
    /// Write the raw project config as a YAML file into the given directory.
    ///
    /// # Arguments
    ///
    /// * `path` - Directory to write `project_config.yaml` into.
    ///
    pub fn write_config_yaml<P: AsRef<Path>>(&mut self, path: P) -> Result<(), Error> {
        if let Some(ref config) = self.config {
            if let Some(ref raw) = config.raw {
                let file_path = path.as_ref().join("project_config.yaml");
                let yaml = serde_yaml::to_string(raw)?;
                let mut file = File::create(file_path)?;
                file.write_all(yaml.as_bytes())?;
            }
        }
        Ok(())
    }

    ///
    /// Return processed samples as a JSON string.
    ///
    /// # Returns
    ///
    /// Processed project as a `String` in JSON format.
    ///
    pub fn to_json_string(&self) -> Result<String, Error> {
        // if self.samples.height() > 1000 {
        //     println!("Project has more than 1K samples; unable to print. Use `save_json` instead.");
        //     return Ok(());
        // }
        let mut json_buf = Vec::new();
        let mut df = self.samples.clone();
        JsonWriter::new(&mut json_buf)
            .with_json_format(JsonFormat::Json)
            .finish(&mut df)?;

        let output = String::from_utf8_lossy(&json_buf).to_string();
        Ok(output)
    }

    ///
    /// Return processed samples as a YAML string.
    ///
    /// # Returns
    ///
    /// Processed project as a `String` in YAML format.
    ///
    pub fn to_yaml_string(&self) -> Result<String, Error> {
        let mut json_buf = Vec::new();
        let mut df = self.samples.clone();
        JsonWriter::new(&mut json_buf)
            .with_json_format(JsonFormat::Json)
            .finish(&mut df)?;

        let value: serde_json::Value = serde_json::from_slice(&json_buf)?;
        let yaml_str = serde_yaml::to_string(&value)?;
        // println!("{}", yaml_str);
        Ok(yaml_str)
    }

    ///
    /// Return processed samples as a CSV-formatted string.
    ///
    /// # Returns
    ///
    /// Processed project as a `String` in CSV format.
    ///
    pub fn to_csv_string(&self) -> Result<String, Error> {
        let mut csv_buf = Vec::new();
        let mut df = self.samples.clone();
        CsvWriter::new(&mut csv_buf)
            .include_header(true)
            .with_separator(b',')
            .finish(&mut df)?;

        let output = String::from_utf8_lossy(&csv_buf);
        // println!("{}", output);
        Ok(output.to_string())
    }

    ///
    /// Recursively apply project modifiers (imports, amendments) to a config.
    ///
    /// # Arguments
    ///
    /// * `config` - The config to modify.
    /// * `base_path` - Base directory for resolving relative import paths.
    /// * `amendments_to_activate` - Optional amendment names to apply.
    ///
    /// # Returns
    ///
    /// The config with all imports merged and amendments applied.
    ///
    fn parse_and_apply_project_modifiers(
        mut config: ProjectConfig,
        base_path: &Path,
        amendments_to_activate: Option<&[String]>,
    ) -> Result<ProjectConfig, Error> {
        // take the modifiers out, leaving None in their place to avoid re-processing.
        if let Some(modifiers) = config.project_modifiers.take() {
            // handle imports first (they are the base)
            if let Some(import_paths) = modifiers.import {
                for import_path_str in import_paths {
                    // resolve the path relative to the current config's directory
                    let import_path = base_path.join(import_path_str);

                    // recursively load and parse the imported config
                    let imported_config =
                        Self::load_project_config(&import_path, amendments_to_activate)?;
                    config = config.with_merge(imported_config);
                }
            }

            // check if there amendments in the actual config file, and then
            // check if the user passed amendments to activate
            if let (Some(defined_amendments), Some(active_amendments)) =
                (modifiers.amend, amendments_to_activate)
            {
                // iterate through the NAMES of the amendments the user wants to activate
                for name_to_activate in active_amendments {
                    if let Some(amendment_variant) = defined_amendments.get(name_to_activate) {
                        // if found, apply it
                        config = config.with_amendment(amendment_variant.clone());
                    } else {
                        // if not found, return an error
                        return Err(Error::AmendmentNotFound(name_to_activate.to_string()));
                    }
                }
            }
        }

        Ok(config)
    }

    ///
    /// Create a new Project from a parsed config by loading sample/subsample CSVs.
    ///
    /// # Arguments
    ///
    /// * `config` - The parsed project configuration.
    /// * `config_dir` - Directory for resolving relative table paths.
    /// * `typed`, `expand_globs` - See [`ProjectBuilder`].
    ///
    /// # Returns
    ///
    /// A fully constructed `Project`, or an error.
    ///
    fn new_from_parsed_config<P>(
        config: ProjectConfig,
        config_dir: P,
        typed: bool,
        expand_globs: bool,
    ) -> Result<Self, Error>
    where
        P: AsRef<Path>,
    {
        let mut names = vec![Self::sample_index(&config)];
        let samples_df_raw = match &config.sample_table {
            Some(sample_table) => {
                let sample_table_path = config_dir.as_ref().join(sample_table);
                read_csv_file(&sample_table_path, typed, &names)?
            }
            None => DataFrame::empty(),
        };

        let subsamples_df: Option<Vec<DataFrame>> = match &config.subsample_table {
            Some(subsample_table) => {
                names.extend(Self::subsample_index(&config));
                let paths = match subsample_table {
                    SubsampleTable::Single(sub) => vec![sub.as_str()],
                    SubsampleTable::Multiple(sub_vector) => {
                        sub_vector.iter().map(|s| s.as_str()).collect()
                    }
                };
                let dfs = paths
                    .into_iter()
                    .map(|sub| read_csv_file(&config_dir.as_ref().join(sub), typed, &names))
                    .collect::<Result<Vec<_>, _>>()?;
                Some(dfs)
            }
            None => None,
        };

        Self::finalize_project_creation(config, samples_df_raw, subsamples_df, typed, expand_globs)
    }

    ///
    /// Finalize project creation by applying sample modifiers and merging subsamples.
    ///
    /// # Arguments
    ///
    /// * `config` - The parsed project configuration.
    /// * `samples_df_raw` - The raw sample table as a DataFrame.
    /// * `subsamples` - Optional subsample DataFrames to merge.
    /// * `typed`, `expand_globs` - See [`ProjectBuilder`].
    ///
    /// # Returns
    ///
    /// A fully constructed `Project`, or an error.
    ///
    fn finalize_project_creation(
        config: ProjectConfig,
        samples_df_raw: DataFrame,
        subsamples: Option<Vec<DataFrame>>,
        typed: bool,
        expand_globs: bool,
    ) -> Result<Self, Error> {
        let sample_table_index = Self::sample_index(&config);
        let subsample_index = Self::subsample_index(&config);

        let samples_raw = cast_to_text(samples_df_raw, &sample_table_index)?;
        let subsamples = subsamples
            .map(|tables| {
                let as_text = |table| {
                    subsample_index
                        .iter()
                        .chain([&sample_table_index])
                        .try_fold(table, |table, name| cast_to_text(table, name))
                };
                tables
                    .into_iter()
                    .map(as_text)
                    .collect::<PolarsResult<Vec<_>>>()
            })
            .transpose()?;

        let mut project = Self {
            // both set by `reprocess`
            sample_table_index: String::new(),
            subsample_table_index: None,
            config: Some(config),
            samples: DataFrame::empty(),
            samples_raw,
            subsamples,
            config_path: None,
            typed,
            expand_globs,
            mixed_columns: HashSet::new(),
            wrapped_columns: HashSet::new(),
            subsample_ids: OnceLock::new(),
        };
        project.reprocess()?;
        Ok(project)
    }

    /// The sample index column a config asks for, or the default one.
    fn sample_index(config: &ProjectConfig) -> String {
        let index = config.sample_table_index.clone();
        index.unwrap_or_else(|| DEFAULT_SAMPLE_TABLE_INDEX.to_string())
    }

    /// The subsample index columns a config asks for, or the default one.
    fn subsample_index(config: &ProjectConfig) -> Vec<String> {
        let index = config.subsample_table_index.clone();
        index.unwrap_or_else(|| vec![DEFAULT_SUBSAMPLE_TABLE_INDEX.to_string()])
    }

    /// The sample names in each subsample table.
    fn subsample_ids(&self) -> &[HashSet<String>] {
        self.subsample_ids.get_or_init(|| {
            let ids_in = |table: &DataFrame| match table.column(&self.sample_table_index) {
                Ok(ids) => {
                    let ids = ids.as_materialized_series().iter();
                    ids.map(|id| id.str_value().into_owned()).collect()
                }
                Err(_) => HashSet::new(),
            };
            self.subsamples.iter().flatten().map(ids_in).collect()
        })
    }

    ///
    /// Apply the config's sample modifiers and subsample merge to a raw sample
    /// table, producing the processed sample table.
    ///
    /// This is the shared processing pipeline used both when a project is first
    /// built and when it is [reprocessed](Self::reprocess). It operates purely
    /// on the in-memory arguments and reads nothing from disk, except file names
    /// when `expand_globs` is set.
    ///
    /// # Arguments
    ///
    /// * `config` - The project configuration whose modifiers are applied.
    /// * `samples_df_raw` - The raw (unprocessed) sample table.
    /// * `subsamples` - Optional subsample tables to merge.
    /// * `sample_table_index` - Name of the sample index column.
    /// * `typed`, `expand_globs` - See [`ProjectBuilder`].
    /// * `wrapped` - Gains the columns where a single value ends up in a list. See
    ///   [`wrapped_columns`](Self::wrapped_columns).
    ///
    /// # Returns
    ///
    /// The processed sample table as a `DataFrame`.
    ///
    fn compute_processed_samples(
        config: &ProjectConfig,
        samples_df_raw: &DataFrame,
        subsamples: Option<&Vec<DataFrame>>,
        sample_table_index: &str,
        typed: bool,
        expand_globs: bool,
        wrapped: &mut HashSet<String>,
    ) -> Result<DataFrame, Error> {
        // no sample table: there is nothing for the modifiers to act on
        if samples_df_raw.width() == 0 {
            return Ok(DataFrame::empty());
        }

        let base: DataFrame = samples_df_raw.clone();
        let mut samples_lf = Some(base.lazy());

        // apply modifiers if they exist and if there is a sample table
        #[allow(clippy::collapsible_if)]
        if let Some(modifiers) = &config.sample_modifiers {
            // make sure they passed a sample table at all
            if let Some(lf) = samples_lf.take() {
                let mut new_lf = lf;

                // REMOVE
                if let Some(cols_to_remove) = &modifiers.remove {
                    new_lf = new_lf.drop(by_name(cols_to_remove, false, false));
                }

                // DUPLICATE
                if let Some(duplicate_map) = &modifiers.duplicate {
                    let schema = new_lf.collect_schema()?;
                    for (old_attribute_name, new_attribute_name) in duplicate_map {
                        if schema.contains(old_attribute_name) {
                            new_lf = new_lf
                                .with_column(col(old_attribute_name).alias(new_attribute_name));
                        }
                    }
                }

                // APPEND
                if let Some(append_map) = &modifiers.append {
                    let schema = new_lf.collect_schema()?;
                    for (new_col_name, value) in append_map {
                        // peppy keeps the value a sample already has
                        if typed || !schema.contains(new_col_name) {
                            new_lf = new_lf.with_column(json_to_lit(value)?.alias(new_col_name))
                        }
                    }
                }

                // IMPLY
                if let Some(imply_rules) = &modifiers.imply {
                    for rule in imply_rules {
                        let schema = new_lf.collect_schema()?;

                        // If any column referenced by the `if` condition is
                        // missing from the table, no sample can match, so skip
                        // the rule entirely.
                        if rule
                            .if_condition
                            .keys()
                            .any(|attr_name| !schema.contains(attr_name.as_str()))
                        {
                            continue;
                        }

                        let mut condition: Option<Expr> = None;
                        for (attr_name, imply_condition) in &rule.if_condition {
                            let col_as_str = col(attr_name).cast(DataType::String);
                            let values = match imply_condition {
                                ImplyCondition::Single(value) => std::slice::from_ref(value),
                                ImplyCondition::Multiple(values) => values,
                            };
                            // compared as text, so a number matches a text cell
                            let attr_cond = values.iter().fold(lit(false), |acc, value| {
                                let text = value.as_str().map_or(value.to_string(), String::from);
                                acc.or(col_as_str.clone().eq(lit(text)))
                            });
                            condition = Some(match condition.take() {
                                None => attr_cond,
                                Some(existing) => existing.and(attr_cond),
                            });
                        }

                        if let Some(cond_expr) = condition {
                            // set together, since `then` may change a column `if` reads
                            let mut implied = Vec::new();
                            for (attr_name, value) in &rule.then_action {
                                // Preserve existing values for non-matching rows;
                                // use null for columns that don't yet exist.
                                let current = schema.get(attr_name);
                                let mut then = json_to_lit(value)?;
                                let mut otherwise = match current {
                                    Some(_) => col(attr_name),
                                    None => lit(NULL),
                                };
                                // a column that holds any list holds only lists
                                match current.map(DataType::is_list) {
                                    Some(true) if !value.is_array() => {
                                        then = json_to_lit(&serde_json::json!([value]))?;
                                        wrapped.insert(attr_name.clone());
                                    }
                                    Some(false) if value.is_array() => {
                                        otherwise = when(otherwise.clone().is_not_null())
                                            .then(concat_list([otherwise])?)
                                            .otherwise(lit(NULL));
                                        wrapped.insert(attr_name.clone());
                                    }
                                    _ => {}
                                }
                                implied.push(
                                    when(cond_expr.clone())
                                        .then(then)
                                        .otherwise(otherwise)
                                        .alias(attr_name),
                                );
                            }
                            new_lf = new_lf.with_columns(implied);
                        }
                    }
                }

                // after all potential modifications, re-assign
                samples_lf = Some(new_lf)
            }
        }

        // a modifier may have made the index column out of a number column
        if let Some(lf) = samples_lf.take() {
            let df = cast_to_text(lf.collect()?, sample_table_index)?;
            // merging a subsample table wraps the single values in its columns
            let was_list = |name: &PlSmallStr| df.schema().get(name).is_some_and(DataType::is_list);
            for table in subsamples.into_iter().flatten() {
                let names = table.schema().iter_names().filter(|name| !was_list(name));
                wrapped.extend(names.map(|name| name.to_string()));
            }
            samples_lf = Some(df.lazy());
        }

        // merge subsamples after modifiers: aggregate each subsample table by index,
        // then left-join onto samples. Subsample columns become list-typed.
        if let Some(sub_dfs) = subsamples {
            if let Some(lf) = samples_lf.take() {
                samples_lf = Some(Self::merge_subsamples(
                    lf,
                    sub_dfs,
                    sample_table_index,
                    typed,
                )?);
            }
        }

        // DERIVE — runs after subsample merge so all columns (including list-typed
        // ones from subsamples) are available. Handles both scalar and list cases.
        if let Some(modifiers) = &config.sample_modifiers {
            if let Some(derive_rule) = &modifiers.derive {
                wrapped.extend(derive_rule.attributes.iter().cloned());
                if let Some(lf) = samples_lf.take() {
                    samples_lf = Some(Self::apply_derive(lf, derive_rule, typed, expand_globs)?);
                }
            }
        }

        // finally, collect the lazy frame
        let samples = match samples_lf {
            Some(lf) => lf.collect()?,
            None => DataFrame::empty(),
        };

        // check sample_table_index column exists and for duplicates (after modifiers,
        // since sample_table_index column may be created by append/derive)
        if samples.height() > 0 {
            let sample_col = samples.column(sample_table_index).map_err(|_| {
                Error::config(format!(
                    "Sample table index column '{}' not found after applying modifiers. \
                     Ensure the column exists in the sample table or is created by sample_modifiers.",
                    sample_table_index
                ))
            })?;
            let has_duplicates = sample_col.n_unique()? < sample_col.len();
            if has_duplicates {
                warn!(
                    "Sample table contains duplicated samples, bugs can appear. \
                     We strongly encourage using subsample tables!"
                );
            }
        }

        Ok(samples)
    }

    ///
    /// Add a single new sample to the project's raw sample table.
    ///
    /// The sample is provided as a JSON object (a map of attribute name to
    /// value) and appended as one new row to [`samples_raw`](Self::samples_raw).
    /// Columns present in the sample but not yet in the raw table are added
    /// (existing rows get null); columns missing from the sample are null for
    /// the new row. Shared columns are cast to the raw table's existing dtype.
    ///
    /// The processed sample table ([`samples`](Self::samples)) is left
    /// untouched. Call [`reprocess`](Self::reprocess) afterward to fold the new
    /// sample into the processed output.
    ///
    /// # Arguments
    ///
    /// * `sample` - A JSON object representing the sample to add.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success. Returns an error if `sample` is not a JSON object,
    /// if its index value (e.g. `sample_name`) already exists in the raw table,
    /// or if a shared column cannot be cast to the existing dtype.
    ///
    pub fn add_sample(&mut self, sample: serde_json::Value) -> Result<(), Error> {
        // reject a duplicate up front: if the sample carries the index key and
        // that value already exists in the raw table, do not modify anything.
        if let Some(index_value) = sample.get(&self.sample_table_index)
            && let Ok(index_col) = self.samples_raw.column(&self.sample_table_index)
        {
            // compare as strings to stay dtype-agnostic
            let needle = match index_value {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            let mut names = index_col.as_materialized_series().iter();
            let exists = names.any(|name| name.str_value() == needle);
            if exists {
                return Err(Error::Processing(format!(
                    "A sample with {} = '{}' already exists in the raw sample table",
                    self.sample_table_index, needle
                )));
            }
        }

        let new_row = json_object_to_dataframe(&sample)?;

        // empty project: the new row becomes the whole raw table
        if self.samples_raw.width() == 0 {
            self.samples_raw = cast_to_text(new_row, &self.sample_table_index)?;
            return Ok(());
        }

        let existing_schema = self.samples_raw.schema().clone();
        let new_schema = new_row.schema().clone();

        // columns in the raw table but missing from the new sample -> typed null
        let mut new_row_exprs: Vec<Expr> = Vec::new();
        for (name, dtype) in existing_schema.iter() {
            if new_schema.get(name.as_str()).is_some() {
                // shared column: cast the new value to the raw table's dtype
                new_row_exprs.push(col(name.clone()).cast(dtype.clone()).alias(name.clone()));
            } else {
                new_row_exprs.push(lit(NULL).cast(dtype.clone()).alias(name.clone()));
            }
        }

        // columns new to the project -> append in the raw table's new order,
        // casting the new row's column to its own inferred dtype (keeps it as-is)
        let mut existing_exprs: Vec<Expr> = existing_schema
            .iter_names()
            .map(|n| col(n.clone()))
            .collect();
        for (name, dtype) in new_schema.iter() {
            if existing_schema.get(name.as_str()).is_none() {
                existing_exprs.push(lit(NULL).cast(dtype.clone()).alias(name.clone()));
                new_row_exprs.push(col(name.clone()).alias(name.clone()));
            }
        }

        // collect both frames with an identical schema (name + order + dtype),
        // then stack. A failed cast on a shared column surfaces here.
        let aligned_existing = self
            .samples_raw
            .clone()
            .lazy()
            .select(existing_exprs)
            .collect()?;
        let aligned_new = new_row
            .lazy()
            .select(new_row_exprs)
            .collect()
            .map_err(|e| {
                Error::Processing(format!(
                    "Failed to align new sample to the raw sample table schema \
                 (incompatible column type?): {e}"
                ))
            })?;

        let mut combined = aligned_existing;
        combined.vstack_mut(&aligned_new)?;
        self.samples_raw = combined;

        Ok(())
    }

    ///
    /// Re-run the sample-processing pipeline using the current in-memory config
    /// and raw sample/subsample tables, without reading anything from disk.
    ///
    /// Recomputes [`samples`](Self::samples) from [`samples_raw`](Self::samples_raw)
    /// and [`subsamples`](Self::subsamples) by re-applying the config's sample
    /// modifiers and subsample merge. Use this after mutating the project config
    /// in memory (e.g. via [`ProjectConfig::set_raw_field`]) so the processed
    /// sample table reflects the changes.
    ///
    /// Note: this does not re-apply project modifiers (imports/amendments), which
    /// require disk access and are already baked into the loaded config.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success, or an error if the config is missing or processing
    /// fails.
    ///
    pub fn reprocess(&mut self) -> Result<(), Error> {
        let config = self
            .config
            .as_ref()
            .ok_or_else(|| Error::config("Cannot reprocess a project without a config."))?;
        let sample_table_index = Self::sample_index(config);

        let mut wrapped = HashSet::new();
        self.samples = Self::compute_processed_samples(
            config,
            &self.samples_raw,
            self.subsamples.as_ref(),
            &sample_table_index,
            self.typed,
            self.expand_globs,
            &mut wrapped,
        )?;
        self.wrapped_columns = wrapped;
        self.subsample_table_index = self
            .subsamples
            .as_ref()
            .map(|_| Self::subsample_index(config));
        self.sample_table_index = sample_table_index;
        self.subsample_ids = OnceLock::new();

        Ok(())
    }

    ///
    /// Merge subsample DataFrames into the samples LazyFrame.
    ///
    /// For each subsample table:
    /// 1. Group by `sample_table_index`, aggregating all value columns into lists
    /// 2. Left-join onto samples
    /// 3. For overlapping columns, subsample list replaces the sample value;
    ///    samples without subsamples get their original value wrapped in a single-element list
    ///
    /// # Arguments
    ///
    /// * `samples_lf` - The samples LazyFrame to merge into.
    /// * `subsamples` - Subsample DataFrames to merge.
    /// * `sample_table_index` - Name of the index column present in both `samples_lf`
    ///   and each subsample DataFrame, used as the join key.
    /// * `typed` - When `false`, blank subsample cells become null and a table
    ///   without `subsample_name` gets one holding its row numbers, as in peppy.
    ///
    /// # Returns
    ///
    /// The merged LazyFrame with subsample columns as lists.
    ///
    fn merge_subsamples(
        samples_lf: LazyFrame,
        subsamples: &[DataFrame],
        sample_table_index: &str,
        typed: bool,
    ) -> Result<LazyFrame, Error> {
        let mut result_lf = samples_lf;
        let idx = PlSmallStr::from_str(sample_table_index);

        for subsample_df in subsamples {
            if subsample_df.height() == 0 {
                continue;
            }

            // a new index column may still hold numbers
            let mut subsample_df = cast_to_text(subsample_df.clone(), sample_table_index)?;
            if !typed {
                let text = dtype_col(&DataType::String).as_selector().as_expr();
                let blank_to_null = when(text.clone().neq(lit("")))
                    .then(text)
                    .otherwise(lit(NULL));
                let has_name = subsample_df.column(DEFAULT_SUBSAMPLE_TABLE_INDEX).is_ok();
                let mut lf = subsample_df.lazy().with_columns([blank_to_null]);
                if !has_name {
                    lf = lf
                        .with_row_index(DEFAULT_SUBSAMPLE_TABLE_INDEX, None)
                        .with_column(col(DEFAULT_SUBSAMPLE_TABLE_INDEX).cast(DataType::String));
                }
                subsample_df = lf.collect()?;
            }

            let value_cols: Vec<PlSmallStr> = subsample_df
                .get_column_names()
                .into_iter()
                .filter(|c| c.as_str() != sample_table_index)
                .cloned()
                .collect();

            if value_cols.is_empty() {
                continue;
            }

            // group by index → value columns become lists
            let agg_exprs: Vec<Expr> = value_cols.iter().map(|c| col(c.clone())).collect();
            let grouped_lf = subsample_df
                .lazy()
                .group_by([col(idx.clone())])
                .agg(agg_exprs);

            let sample_schema = result_lf.collect_schema()?;

            let suffix = "_subsample";
            result_lf = result_lf.join(
                grouped_lf,
                [col(idx.clone())],
                [col(idx.clone())],
                JoinArgs::new(JoinType::Left).with_suffix(Some(PlSmallStr::from_str(suffix))),
            );

            // coalesce overlapping columns: subsample list has priority
            for col_name in &value_cols {
                let suffixed = format!("{}{}", col_name, suffix);
                if sample_schema.contains(col_name.as_str()) {
                    result_lf = result_lf
                        .with_column(
                            when(col(PlSmallStr::from_str(&suffixed)).is_not_null())
                                .then(col(PlSmallStr::from_str(&suffixed)))
                                .otherwise(concat_list([col(col_name.clone())]).unwrap())
                                .alias(col_name.clone()),
                        )
                        .drop(cols([suffixed.as_str()]));
                }
                // new columns from subsamples are already added by the join
            }
        }

        Ok(result_lf)
    }

    /// Apply derive modifier on a LazyFrame, handling both scalar and List columns.
    ///
    /// For scalar columns, applies the when-then derive chain directly.
    /// For List columns (from subsample merge), explodes to scalar rows first,
    /// applies the derive chain, then implodes back. Attributes the table does not
    /// have are skipped.
    fn apply_derive(
        lf: LazyFrame,
        derive_rule: &crate::config::DeriveRule,
        typed: bool,
        expand_globs: bool,
    ) -> Result<LazyFrame, Error> {
        let mut result = lf;

        for col_to_derive in &derive_rule.attributes {
            let schema = result.collect_schema()?;
            if !schema.contains(col_to_derive) {
                continue;
            }
            let before = result.clone().select([col(col_to_derive)]);

            let mut involved_cols: Vec<String> = vec![col_to_derive.clone()];
            for template in derive_rule.sources.values() {
                involved_cols.extend(extract_template_columns(template));
            }
            involved_cols.sort();
            involved_cols.dedup();

            let list_cols: Vec<String> = involved_cols
                .iter()
                .filter(|c| matches!(schema.get(c.as_str()), Some(DataType::List(_))))
                .cloned()
                .collect();

            // build the when-then derive chain
            let mut final_expr = col(col_to_derive);
            for (key, template) in &derive_rule.sources {
                let template_expr = build_derive_template_expr(template, &schema, typed)?;
                final_expr = when(
                    col(col_to_derive)
                        .cast(DataType::String)
                        .eq(lit(key.clone())),
                )
                .then(template_expr)
                .otherwise(final_expr);
            }

            if list_cols.is_empty() {
                // scalar path — apply directly
                result = result.with_column(final_expr.alias(col_to_derive));
            } else {
                // list path — explode, derive, implode back
                let row_idx = "__derive_row_idx";
                let mut work = result.with_row_index(row_idx, None);

                let explode_names: Vec<&str> = list_cols.iter().map(|c| c.as_str()).collect();
                work = work.explode(
                    cols(explode_names),
                    ExplodeOptions {
                        empty_as_null: true,
                        keep_nulls: true,
                    },
                );
                work = work.with_column(final_expr.alias(col_to_derive));

                // re-aggregate: implode exploded + derived cols, first() for the rest
                let agg_schema = work.collect_schema()?;
                let mut cols_to_implode = list_cols;
                if !cols_to_implode.contains(&col_to_derive.to_string()) {
                    cols_to_implode.push(col_to_derive.clone());
                }

                let agg_exprs: Vec<Expr> = agg_schema
                    .iter_names()
                    .filter(|n| n.as_str() != row_idx)
                    .map(|n| {
                        if cols_to_implode.iter().any(|c| c.as_str() == n.as_str()) {
                            col(n.clone())
                        } else {
                            col(n.clone()).first()
                        }
                    })
                    .collect();

                result = work
                    .group_by([col(row_idx)])
                    .agg(agg_exprs)
                    .sort([row_idx], SortMultipleOptions::default())
                    .drop(cols([row_idx]));
            }

            if expand_globs {
                let mut df = result.collect()?;
                let expanded =
                    Self::expand_derived(&before.collect()?[0], df.column(col_to_derive)?)?;
                df.with_column(expanded)?;
                result = df.lazy();
            }
        }

        Ok(result)
    }

    /// Expand wildcards in the cells of `after` that deriving changed. The column
    /// becomes a list column if any pattern matches several files.
    fn expand_derived(before: &Column, after: &Column) -> PolarsResult<Column> {
        let mut cells: Vec<Option<Vec<String>>> = Vec::with_capacity(after.len());
        for row in 0..after.len() {
            let value = after.get(row)?;
            let texts: Vec<String> = match &value {
                AnyValue::Null => {
                    cells.push(None);
                    continue;
                }
                AnyValue::List(items) => {
                    let items = items.cast(&DataType::String)?;
                    let texts = items.str()?.iter().flatten();
                    texts.map(str::to_string).collect()
                }
                other => vec![other.str_value().into_owned()],
            };
            cells.push(Some(if before.get(row)? == value {
                texts
            } else {
                texts.iter().flat_map(|text| expand_glob(text)).collect()
            }));
        }

        let is_list = matches!(after.dtype(), DataType::List(_))
            || cells.iter().flatten().any(|texts| texts.len() > 1);
        let series = if is_list {
            let lists = cells
                .into_iter()
                .map(|cell| cell.map(|texts| Series::new(PlSmallStr::EMPTY, texts)));
            lists.collect::<ListChunked>().into_series()
        } else {
            let texts = cells.into_iter().map(|cell| cell.and_then(|mut c| c.pop()));
            texts.collect::<StringChunked>().into_series()
        };
        Ok(series.with_name(after.name().clone()).into())
    }

    ///
    /// Iterate over the processed samples in the project.
    ///
    /// # Returns
    ///
    /// An iterator over processed samples.
    ///
    pub fn iter_samples(&self) -> impl Iterator<Item = Sample<'_>> {
        (0..self.samples.height()).map(|row| self.read_sample(&self.samples, row).unwrap())
    }

    ///
    /// Iterate over the raw, unprocessed samples in the project.
    ///
    /// # Returns
    ///
    /// A [`SamplesIter`] over raw samples (before modifiers).
    ///
    pub fn iter_samples_raw(&'_ self) -> SamplesIter<'_> {
        SamplesIter::new(&self.samples_raw)
    }

    ///
    /// Generate a WDL input JSON string by mapping sample columns to WDL inputs.
    ///
    /// # Arguments
    ///
    /// * `options` - WDL input parsing options (source file, name, etc.).
    ///
    /// # Returns
    ///
    /// A pretty-printed JSON string of mapped WDL inputs per sample.
    ///
    #[cfg(feature = "wdl")]
    pub fn to_mapped_wdl_input(&self, options: WdlInputParsingOptions) -> Result<String, Error> {
        use serde_json::{Map, Value};

        // Get the wdl file input schema -- this function is in a helper module
        // and i basically ripped it out of the sprocket repository for now
        // since it works so well
        let input_schema = get_inputs_from_wdl(options)
            .map_err(|e| Error::Processing(format!("WDL parsing error: {}", e)))?;

        // Grab all the columns in our sample table
        let pep_columns: std::collections::HashSet<&str> = self
            .samples
            .get_column_names()
            .into_iter()
            .map(|c| c.as_str())
            .collect();

        // Verify that the PEP has all the necessary attributes
        for (key, value) in &input_schema {
            // Assume key is "workflow_name.input_name", we just want "input_name"
            let wdl_input_name = key.split('.').last().unwrap_or(key);

            if let Some(s) = value.as_str() {
                if s.contains("<REQUIRED>") && !pep_columns.contains(wdl_input_name) {
                    return Err(Error::ProjectMissingAttribute(wdl_input_name.to_string()));
                }
            }
        }

        let mut populated_samples: Vec<Value> = Vec::with_capacity(self.len());

        for sample in self.iter_samples() {
            let mut sample_map = Map::new();
            for (key, _) in &input_schema {
                let wdl_input_name = key.split('.').last().unwrap_or(key);

                // If the PEP has this column, get the value and add it to the JSON
                if let Some(any_value) = sample.get(wdl_input_name) {
                    let json_value = crate::utils::any_value_to_json(any_value.clone());
                    sample_map.insert(wdl_input_name.to_string(), json_value);
                }
            }
            populated_samples.push(Value::Object(sample_map));
        }

        // Return the populated samples as a JSON Value array
        Ok(
            serde_json::to_string_pretty(&Value::Array(populated_samples)).map_err(|e| {
                crate::error::Error::Io(std::io::Error::new(std::io::ErrorKind::Other, e))
            })?,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use pretty_assertions::assert_eq;
    use rstest::*;
    use serde_json::json;

    #[fixture]
    fn basic_csv() -> &'static str {
        "../example-peps/example_basic/sample_table.csv"
    }

    #[fixture]
    fn basic_pep() -> &'static str {
        "../example-peps/example_basic/project_config.yaml"
    }

    #[fixture]
    fn new_st_index() -> &'static str {
        "../example-peps/example_new_st_index/project_config.yaml"
    }

    #[fixture]
    fn remove_pep() -> &'static str {
        "../example-peps/example_remove/project_config.yaml"
    }

    #[fixture]
    fn duplicate_pep() -> &'static str {
        "../example-peps/example_duplicate/project_config.yaml"
    }

    #[fixture]
    fn append_pep() -> &'static str {
        "../example-peps/example_append/project_config.yaml"
    }

    #[fixture]
    fn imply_pep() -> &'static str {
        "../example-peps/example_imply/project_config.yaml"
    }

    #[fixture]
    fn imply_missing_col_pep() -> &'static str {
        "../example-peps/example_imply_missing_col/project_config.yaml"
    }

    #[fixture]
    fn derive_pep() -> &'static str {
        "../example-peps/example_derive/project_config.yaml"
    }

    #[fixture]
    fn import_pep() -> &'static str {
        "../example-peps/example_imports/project_config.yaml"
    }

    #[fixture]
    fn amendments1_pep() -> &'static str {
        "../example-peps/example_amendments1/project_config.yaml"
    }

    #[rstest]
    fn pep_from_csv(basic_csv: &'static str) {
        let proj = Project::from_csv(basic_csv);
        assert_eq!(proj.is_ok(), true);
    }

    #[test]
    fn pep_from_csv_url() {
        let url = "https://raw.githubusercontent.com/pepkit/peppy/refs/heads/master/example_peps-cfg2/example_basic/sample_table.csv";
        let proj = Project::from_csv(url).unwrap().build();
        assert!(proj.is_ok());
        let proj = proj.unwrap();
        assert!(proj.len() > 0);
    }

    #[rstest]
    #[case("../example-peps/example_basic/project_config.yaml")]
    #[case("../example-peps/example_new_st_index/project_config.yaml")]
    #[case("../example-peps/example_remove/project_config.yaml")]
    #[case("../example-peps/example_duplicate/project_config.yaml")]
    #[case("../example-peps/example_append/project_config.yaml")]
    #[case("../example-peps/example_imply/project_config.yaml")]
    #[case("../example-peps/example_imply_missing_col/project_config.yaml")]
    #[case("../example-peps/example_derive/project_config.yaml")]
    #[case("../example-peps/example_imports/project_config.yaml")]
    #[case("../example-peps/example_amendments1/project_config.yaml")]
    #[case("../example-peps/example_derive_imply/project_config.yaml")]
    #[case("../example-peps/example_derive_sample_name/project_config.yaml")]
    fn instantiate_pep(#[case] cfg_path: &'static str) {
        let proj = Project::from_config(cfg_path).build();
        let proj = proj.unwrap();
        println!("{:?}", proj.samples);
        // assert_eq!(proj.is_ok(), true);
    }

    #[rstest]
    fn test_derive_sample_name() {
        let proj =
            Project::from_config("../example-peps/example_derive_sample_name/project_config.yaml")
                .build()
                .unwrap();

        let sample_names: Vec<String> = proj
            .samples
            .column("sample_name")
            .unwrap()
            .str()
            .unwrap()
            .iter()
            .flatten()
            .map(|s| s.to_string())
            .collect();

        assert_eq!(
            sample_names,
            vec!["EIF5A_Paclitaxel", "EIF5A_Vorinostat", "EIF5A_untreated"]
        );
    }

    #[rstest]
    fn test_new_st_index(new_st_index: &'static str) {
        let proj = Project::from_config(new_st_index).build();
        assert_eq!(proj.is_ok(), true);

        let proj = proj.unwrap();
        assert_eq!(proj.sample_table_index, "id");

        let sample1 = proj.get_sample("frog_1");
        assert_eq!(sample1.is_ok(), true);

        let sample1 = sample1.unwrap();
        assert_eq!(sample1.is_some(), true);
    }

    #[rstest]
    fn remove_pep_project(remove_pep: &'static str) {
        let proj = Project::from_config(remove_pep).build();
        assert_eq!(proj.is_ok(), true);

        let samples = proj.unwrap().samples;
        let cols = samples.get_column_names();
        assert_eq!(cols, &["sample_name", "organism"])
    }

    #[rstest]
    fn duplicate_pep_project(duplicate_pep: &'static str) {
        let proj = Project::from_config(duplicate_pep).build();
        assert_eq!(proj.is_ok(), true);

        let samples = proj.unwrap().samples;
        let cols = samples.get_column_names();
        assert_eq!(cols, &["sample_name", "organism", "time", "animal"])
    }

    #[rstest]
    fn append_pep_project(append_pep: &'static str) {
        let proj = Project::from_config(append_pep).build();
        assert_eq!(proj.is_ok(), true);

        let samples = proj.unwrap().samples;
        let cols = samples.get_column_names();
        assert_eq!(cols, &["sample_name", "organism", "time", "read_type"])
    }

    #[rstest]
    fn imply_pep_project(imply_pep: &'static str) {
        let proj = Project::from_config(imply_pep).build();
        // let proj = proj.unwrap();
        assert_eq!(proj.is_ok(), true);

        println!("{:?}", proj.unwrap().samples);
    }

    /// Regression test for issue #55: an imply rule whose `if` column is
    /// missing from the sample table must be skipped, not raise an error.
    #[rstest]
    fn imply_missing_if_column(imply_missing_col_pep: &'static str) {
        let proj = Project::from_config(imply_missing_col_pep).build();
        assert_eq!(proj.is_ok(), true);

        let samples = proj.unwrap().samples;
        // the `organism` column referenced by `if` never gets created
        let cols = samples.get_column_names();
        assert_eq!(cols, &["sample_name", "protocol", "genome"]);

        // genome is left untouched since the rule matched no samples
        let genomes: Vec<String> = samples
            .column("genome")
            .unwrap()
            .str()
            .unwrap()
            .iter()
            .flatten()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(genomes, vec!["hg38", "hg38"]);
    }

    #[rstest]
    fn derive_pep_project(derive_pep: &'static str) {
        let proj = Project::from_config(derive_pep).build();
        assert_eq!(proj.is_ok(), true);

        let correct_vals = vec![
            format!(
                "{}/data/lab/project/pig_0h.fastq",
                std::env::var("HOME").unwrap()
            ),
            format!(
                "{}/data/lab/project/pig_1h.fastq",
                std::env::var("HOME").unwrap()
            ),
            "/path/from/collaborator/weirdNamingScheme_id_003.fastq".to_string(),
            "/path/from/collaborator/weirdNamingScheme_id_004.fastq".to_string(),
        ];
        let proj = proj.unwrap();
        let protocol_values = proj
            .samples
            .column("file_path")
            .unwrap()
            .str()
            .unwrap()
            .iter()
            .flatten()
            .collect::<Vec<_>>();
        assert_eq!(protocol_values, correct_vals);
    }

    #[rstest]
    fn import_pep_project(import_pep: &'static str) {
        let proj = Project::from_config(import_pep).build();
        assert_eq!(proj.is_ok(), true);
        assert_eq!(
            proj.unwrap().samples.get_column_names(),
            vec!["sample_name", "protocol", "file", "imported_attr"]
        );
    }

    #[rstest]
    fn import_amendments1_pep(amendments1_pep: &'static str) {
        let proj = Project::from_config(amendments1_pep)
            .with_amendments(&["newLib".to_string()])
            .build();

        assert_eq!(proj.is_ok(), true);
        let correct_vals = vec!["ABCD", "ABCD", "ABCD", "ABCD"];
        let proj = proj.unwrap();
        let protocol_values = proj
            .samples
            .column("protocol")
            .unwrap()
            .str()
            .unwrap()
            .iter()
            .flatten()
            .collect::<Vec<_>>();
        assert_eq!(protocol_values, correct_vals);

        // do it again, but without an amendment
        let proj = Project::from_config(amendments1_pep).build();

        assert_eq!(proj.is_ok(), true);

        let correct_vals = vec!["RRBS", "RRBS", "RRBS", "RRBS"];
        let proj = proj.unwrap();
        let protocol_values = proj
            .samples
            .column("protocol")
            .unwrap()
            .str()
            .unwrap()
            .iter()
            .flatten()
            .collect::<Vec<_>>();
        assert_eq!(protocol_values, correct_vals);
    }

    #[rstest]
    fn activate_amendments_at_runtime(amendments1_pep: &'static str, basic_pep: &'static str) {
        // build base project (no amendment active)
        let mut proj = Project::from_config(amendments1_pep).build().unwrap();

        // available amendments are discoverable at runtime
        let mut names = proj.list_amendments().unwrap();
        names.sort();
        assert_eq!(names, vec!["newLib".to_string(), "newLib2".to_string()]);

        let protocol = |p: &Project| {
            p.samples
                .column("protocol")
                .unwrap()
                .str()
                .unwrap()
                .iter()
                .flatten()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(protocol(&proj), vec!["RRBS"; 4]);

        // activate an amendment in place; the project is reloaded from disk
        proj.activate_amendments(&["newLib".to_string()]).unwrap();
        assert_eq!(protocol(&proj), vec!["ABCD"; 4]);
        // config_path is retained across activation, so it can be repeated
        proj.activate_amendments(&["newLib2".to_string()]).unwrap();
        assert_eq!(protocol(&proj), vec!["EFGH"; 4]);

        // deactivating reverts to the base (unamended) state
        proj.deactivate_amendments().unwrap();
        assert_eq!(protocol(&proj), vec!["RRBS"; 4]);
        // amendments remain discoverable after deactivation
        let mut names = proj.list_amendments().unwrap();
        names.sort();
        assert_eq!(names, vec!["newLib".to_string(), "newLib2".to_string()]);

        // a PEP without amendments returns a clear error instead of a silent no-op
        let mut plain = Project::from_config(basic_pep).build().unwrap();
        assert!(plain.list_amendments().is_err());
        assert!(
            plain
                .activate_amendments(&["whatever".to_string()])
                .is_err()
        );
        // deactivating a PEP without amendments is a harmless reload, not an error
        assert!(plain.deactivate_amendments().is_ok());
    }

    #[rstest]
    fn reprocess_applies_config_change(basic_pep: &'static str) {
        use crate::config::SampleModifiers;
        use indexmap::IndexMap;

        let mut proj = Project::from_config(basic_pep).build().unwrap();
        // basic pep has no `read_type` column before any modifier is applied
        assert!(proj.samples.column("read_type").is_err());

        // add an APPEND modifier to the in-memory config, then reprocess
        let mut append = IndexMap::new();
        append.insert("read_type".to_string(), json!("SINGLE"));
        proj.config.as_mut().unwrap().sample_modifiers = Some(SampleModifiers {
            remove: None,
            append: Some(append),
            duplicate: None,
            imply: None,
            derive: None,
        });

        proj.reprocess().unwrap();

        // the new column is now present with the appended value on every row
        let read_type: Vec<String> = proj
            .samples
            .column("read_type")
            .unwrap()
            .str()
            .unwrap()
            .iter()
            .flatten()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(read_type, vec!["SINGLE"; proj.len()]);

        // reprocess is idempotent: running again keeps the same result
        proj.reprocess().unwrap();
        assert_eq!(proj.samples.column("read_type").unwrap().len(), proj.len());
    }

    #[rstest]
    fn reprocess_preserves_raw_samples(basic_pep: &'static str) {
        let mut proj = Project::from_config(basic_pep).build().unwrap();
        let raw_before = proj.samples_raw.clone();
        proj.reprocess().unwrap();
        // reprocessing recomputes `samples` from `samples_raw` and leaves the raw
        // table untouched
        assert!(proj.samples_raw.equals(&raw_before));
        assert_eq!(proj.len(), 2);
    }

    #[rstest]
    fn get_sample_from_pep(basic_pep: &'static str) {
        let proj = Project::from_config(basic_pep).build();
        assert_eq!(proj.is_ok(), true);

        let proj = proj.unwrap();
        let sample = proj.get_sample("frog_1");

        assert_eq!(sample.is_ok(), true);

        let sample = sample.unwrap();
        assert_eq!(sample.is_some(), true);

        let sample = sample.unwrap();
        assert_eq!(sample.get("file").is_some(), true);
        assert_eq!(
            sample.get("file").unwrap().str_value(),
            "data/frog1_data.txt"
        );
    }

    #[rstest]
    fn iterate_samples(basic_pep: &'static str) {
        let proj = Project::from_config(basic_pep).build();
        assert_eq!(proj.is_ok(), true);

        let proj = proj.unwrap();
        let samples = proj.iter_samples().collect::<Vec<Sample<'_>>>();

        assert_eq!(samples.len(), 2);
    }

    #[rstest]
    fn iterate_samples_get_values(basic_pep: &'static str) {
        let proj = Project::from_config(basic_pep).build();
        assert_eq!(proj.is_ok(), true);

        let mut proj = proj.unwrap();
        let samples = proj
            .iter_samples()
            .filter_map(|s| s.get("file").map(|av| av.str_value().to_string()))
            .collect::<Vec<String>>();

        assert_eq!(samples.len(), 2);
        assert_eq!(samples, &["data/frog1_data.txt", "data/frog2_data.txt"]);

        proj.write_json("/tmp/peprs_test_output.json").unwrap();
    }

    #[rstest]
    fn test_save_json(basic_pep: &'static str) {
        let mut proj = Project::from_config(basic_pep).build().unwrap();
        let path = "/tmp/peprs_test_save.json";

        proj.write_json(path).unwrap();

        let content = std::fs::read_to_string(path).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&content).unwrap();

        let arr = parsed.as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["sample_name"], "frog_1");
        assert_eq!(arr[1]["sample_name"], "frog_2");

        std::fs::remove_file(path).ok();
    }

    #[rstest]
    fn test_save_yaml(basic_pep: &'static str) {
        let mut proj = Project::from_config(basic_pep).build().unwrap();
        let path = "/tmp/peprs_test_save.yaml";

        proj.write_yaml(path).unwrap();

        let content = std::fs::read_to_string(path).unwrap();
        let parsed: serde_yaml::Value = serde_yaml::from_str(&content).unwrap();

        let arr = parsed.as_sequence().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["sample_name"].as_str().unwrap(), "frog_1");
        assert_eq!(arr[1]["sample_name"].as_str().unwrap(), "frog_2");

        std::fs::remove_file(path).ok();
    }

    #[rstest]
    fn test_save_csv(basic_pep: &'static str) {
        let mut proj = Project::from_config(basic_pep).build().unwrap();
        let path = "/tmp/peprs_test_save.csv";

        proj.write_csv(path).unwrap();

        let content = std::fs::read_to_string(path).unwrap();
        let lines: Vec<&str> = content.lines().collect();
        // header + 2 data rows
        assert_eq!(lines.len(), 3);
        assert!(lines[0].contains("sample_name"));
        assert!(lines[1].contains("frog_1"));
        assert!(lines[2].contains("frog_2"));

        std::fs::remove_file(path).ok();
    }

    // --- Subsample tests ---

    #[rstest]
    #[case("../example-peps/example_subtable1/project_config.yaml")]
    #[case("../example-peps/example_subtable2/project_config.yaml")]
    #[case("../example-peps/example_subtable3/project_config.yaml")]
    #[case("../example-peps/example_subtable4/project_config.yaml")]
    #[case("../example-peps/example_subtable5/project_config.yaml")]
    fn instantiate_subtable_pep(#[case] cfg_path: &str) {
        let proj = Project::from_config(cfg_path).build();
        assert!(proj.is_ok(), "Failed to build: {:?}", proj.err());
    }

    #[rstest]
    fn subtable1_basic_merge() {
        let proj = Project::from_config("../example-peps/example_subtable1/project_config.yaml")
            .build()
            .unwrap();

        // after re-aggregation, should have 3 samples (sorted by sample_name)
        assert_eq!(proj.samples.height(), 3);

        let file_col = proj.samples.column("file").unwrap();
        // file column should be list type (subsamples were merged)
        assert!(
            matches!(file_col.dtype(), DataType::List(_)),
            "Expected List type for 'file', got {:?}",
            file_col.dtype()
        );

        // sorted order: frog_1 (idx 0), frog_2 (idx 1), frog_3 (idx 2)
        // frog_1 should have 3 file values
        let frog1_files = file_col.list().unwrap().get_as_series(0).unwrap();
        assert_eq!(frog1_files.len(), 3);

        // frog_2 should have 2 file values
        let frog2_files = file_col.list().unwrap().get_as_series(1).unwrap();
        assert_eq!(frog2_files.len(), 2);

        // frog_3 has no subsamples — its original value should be wrapped in a single-element list
        let frog3_files = file_col.list().unwrap().get_as_series(2).unwrap();
        assert_eq!(frog3_files.len(), 1);

        // subsample_name column should have been added
        assert!(proj.samples.column("subsample_name").is_ok());
    }

    #[rstest]
    fn subtable4_multiple_value_columns() {
        let proj = Project::from_config("../example-peps/example_subtable4/project_config.yaml")
            .build()
            .unwrap();

        // read1 and read2 should both be list columns
        let read1_col = proj.samples.column("read1").unwrap();
        let read2_col = proj.samples.column("read2").unwrap();
        assert!(matches!(read1_col.dtype(), DataType::List(_)));
        assert!(matches!(read2_col.dtype(), DataType::List(_)));

        // sorted order: frog_1 is idx 0
        // frog_1 has 3 subsamples for read1/read2
        let frog1_read1 = read1_col.list().unwrap().get_as_series(0).unwrap();
        assert_eq!(frog1_read1.len(), 3);
    }

    #[rstest]
    fn subtable2_derive_with_subsamples() {
        let proj = Project::from_config("../example-peps/example_subtable2/project_config.yaml")
            .build()
            .unwrap();

        let file_col = proj.samples.column("file").unwrap();
        assert!(
            matches!(file_col.dtype(), DataType::List(_)),
            "Expected List type for 'file', got {:?}",
            file_col.dtype()
        );

        // sorted: frog_1(0), frog_2(1), frog_3(2), frog_4(3)
        // frog_1: local_files with file_id=[a,b,c] → 3 derived paths
        let frog1 = file_col.list().unwrap().get_as_series(0).unwrap();
        assert_eq!(frog1.len(), 3);
        let frog1_vals: Vec<String> = frog1
            .str()
            .unwrap()
            .iter()
            .flatten()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            frog1_vals,
            vec![
                "../data/frog1a_data.txt",
                "../data/frog1b_data.txt",
                "../data/frog1c_data.txt",
            ]
        );

        // frog_2: local_files with file_id=[a,b] → 2 derived paths
        let frog2 = file_col.list().unwrap().get_as_series(1).unwrap();
        assert_eq!(frog2.len(), 2);

        // frog_3: local_files_unmerged (no file_id) → 1 derived path
        let frog3 = file_col.list().unwrap().get_as_series(2).unwrap();
        assert_eq!(frog3.len(), 1);
        let frog3_val = frog3.str().unwrap().get(0).unwrap();
        assert_eq!(frog3_val, "../data/frog3_data.txt");

        // frog_4: local_files_unmerged → 1 derived path
        let frog4 = file_col.list().unwrap().get_as_series(3).unwrap();
        assert_eq!(frog4.len(), 1);
        let frog4_val = frog4.str().unwrap().get(0).unwrap();
        assert_eq!(frog4_val, "../data/frog4_data.txt");
    }

    #[rstest]
    fn subtable3_derive_with_subsamples() {
        let proj = Project::from_config("../example-peps/example_subtable3/project_config.yaml")
            .build()
            .unwrap();

        let file_col = proj.samples.column("file").unwrap();
        assert!(
            matches!(file_col.dtype(), DataType::List(_)),
            "Expected List type for 'file', got {:?}",
            file_col.dtype()
        );

        // frog_1: local_files with file_id=[a,b,c] → 3 derived paths
        let frog1 = file_col.list().unwrap().get_as_series(0).unwrap();
        assert_eq!(frog1.len(), 3);
        let frog1_vals: Vec<String> = frog1
            .str()
            .unwrap()
            .iter()
            .flatten()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            frog1_vals,
            vec![
                "../data/frog1a_data.txt",
                "../data/frog1b_data.txt",
                "../data/frog1c_data.txt",
            ]
        );

        // frog_2-4: local_files_unmerged → uses {identifier}*_data.txt
        let frog2 = file_col.list().unwrap().get_as_series(1).unwrap();
        assert_eq!(frog2.len(), 1);
        let frog2_val = frog2.str().unwrap().get(0).unwrap();
        assert_eq!(frog2_val, "../data/frog2*_data.txt");
    }

    #[rstest]
    fn test_get_samples(basic_pep: &'static str) {
        let proj = Project::from_config(basic_pep).build().unwrap();

        let samples = proj.get_samples(vec!["frog_1", "frog_2"]).unwrap();
        assert_eq!(samples.len(), 2);
        assert_eq!(
            samples[0].get("sample_name").unwrap().to_string(),
            r#""frog_1""#
        );
        assert_eq!(
            samples[1].get("sample_name").unwrap().to_string(),
            r#""frog_2""#
        );
    }

    #[rstest]
    fn test_get_samples_with_missing(basic_pep: &'static str) {
        let proj = Project::from_config(basic_pep).build().unwrap();

        let samples = proj.get_samples(vec!["frog_1", "nonexistent"]).unwrap();
        assert_eq!(samples.len(), 1);
    }

    #[rstest]
    fn test_get_samples_empty(basic_pep: &'static str) {
        let proj = Project::from_config(basic_pep).build().unwrap();

        let samples = proj.get_samples(vec![]).unwrap();
        assert_eq!(samples.len(), 0);
    }

    #[fixture]
    fn basic_sample_yaml() -> &'static str {
        "../example-peps/example_basic/samples.yaml"
    }

    #[rstest]
    fn test_from_sample_yaml(basic_sample_yaml: &'static str) {
        let proj = Project::from_sample_yaml(basic_sample_yaml)
            .build()
            .unwrap();
        assert_eq!(proj.len(), 2);
        let sample = proj.get_sample("frog_1").unwrap().unwrap();
        assert_eq!(
            *sample.get("protocol").unwrap(),
            AnyValue::String("anySampleType")
        );
    }

    #[rstest]
    fn test_from_sample_yaml_with_index(basic_sample_yaml: &'static str) {
        let proj = Project::from_sample_yaml(basic_sample_yaml)
            .with_sample_table_index("sample_name".to_string())
            .build()
            .unwrap();
        assert_eq!(proj.len(), 2);
    }

    #[test]
    fn test_from_sample_yaml_nonexistent() {
        let result = Project::from_sample_yaml("nonexistent.yaml").build();
        assert!(result.is_err());
    }

    // --- add_sample tests ---

    #[rstest]
    fn add_sample_appends_raw_only(basic_pep: &'static str) {
        let mut proj = Project::from_config(basic_pep).build().unwrap();
        let raw_before = proj.samples_raw.height();
        let processed_before = proj.samples.height();

        proj.add_sample(serde_json::json!({
            "sample_name": "frog_3",
            "protocol": "anySampleType",
            "file": "data/frog3_data.txt",
        }))
        .unwrap();

        // raw grows by one; processed is untouched
        assert_eq!(proj.samples_raw.height(), raw_before + 1);
        assert_eq!(proj.samples.height(), processed_before);

        // the new sample is discoverable in the raw table
        let names: Vec<String> = proj
            .samples_raw
            .column("sample_name")
            .unwrap()
            .str()
            .unwrap()
            .iter()
            .flatten()
            .map(|s| s.to_string())
            .collect();
        assert!(names.contains(&"frog_3".to_string()));
    }

    #[rstest]
    fn add_sample_then_reprocess_reflects_it(basic_pep: &'static str) {
        let mut proj = Project::from_config(basic_pep).build().unwrap();
        let processed_before = proj.samples.height();

        proj.add_sample(serde_json::json!({
            "sample_name": "frog_3",
            "protocol": "anySampleType",
            "file": "data/frog3_data.txt",
        }))
        .unwrap();

        proj.reprocess().unwrap();
        assert_eq!(proj.samples.height(), processed_before + 1);
    }

    #[rstest]
    fn add_sample_with_new_column(basic_pep: &'static str) {
        let mut proj = Project::from_config(basic_pep).build().unwrap();
        assert!(proj.samples_raw.column("new_attr").is_err());

        proj.add_sample(serde_json::json!({
            "sample_name": "frog_3",
            "new_attr": "hello",
        }))
        .unwrap();

        // the new column exists; pre-existing rows are null, the new row has the value
        let col = proj.samples_raw.column("new_attr").unwrap();
        assert_eq!(col.len(), proj.samples_raw.height());
        let last = col
            .str()
            .unwrap()
            .get(proj.samples_raw.height() - 1)
            .unwrap();
        assert_eq!(last, "hello");
        assert!(col.str().unwrap().get(0).is_none());
    }

    #[rstest]
    fn add_sample_with_missing_column(basic_pep: &'static str) {
        let mut proj = Project::from_config(basic_pep).build().unwrap();

        // omit the "file" column that the basic pep has
        proj.add_sample(serde_json::json!({
            "sample_name": "frog_3",
            "protocol": "anySampleType",
        }))
        .unwrap();

        let file_col = proj.samples_raw.column("file").unwrap();
        // the new (last) row is null for the omitted column
        assert!(file_col.get(proj.samples_raw.height() - 1).unwrap() == AnyValue::Null);
    }

    #[rstest]
    fn add_sample_rejects_duplicate(basic_pep: &'static str) {
        let mut proj = Project::from_config(basic_pep).build().unwrap();
        let raw_before = proj.samples_raw.clone();

        // frog_1 already exists in the basic pep
        let result = proj.add_sample(serde_json::json!({
            "sample_name": "frog_1",
            "protocol": "anySampleType",
        }));

        assert!(result.is_err());
        // raw table is unchanged on rejection
        assert!(proj.samples_raw.equals_missing(&raw_before));
    }

    #[rstest]
    fn add_sample_rejects_non_object(basic_pep: &'static str) {
        let mut proj = Project::from_config(basic_pep).build().unwrap();
        assert!(
            proj.add_sample(serde_json::json!(["not", "an", "object"]))
                .is_err()
        );
        assert!(proj.add_sample(serde_json::json!("scalar")).is_err());
    }

    // --- same values as peppy: with_typed(false), with_expand_globs(true) ---

    /// Write a PEP to its own temp folder and return a builder for it.
    fn temp_pep(name: &str, files: &[(&str, &str)]) -> (PathBuf, ProjectBuilder) {
        let dir = std::env::temp_dir().join(format!("peprs_{name}_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (file, text) in files {
            std::fs::write(dir.join(file), text).unwrap();
        }
        let builder = Project::from_config(dir.join("config.yaml"));
        (dir, builder)
    }

    fn samples_as_json(proj: &Project) -> serde_json::Value {
        proj.iter_samples()
            .map(|sample| {
                sample
                    .iter()
                    .map(|(k, v)| (k.clone(), crate::utils::any_value_to_json(v.clone())))
                    .collect::<serde_json::Map<_, _>>()
            })
            .collect()
    }

    const CODES: [(&str, &str); 2] = [
        (
            "config.yaml",
            "sample_table: samples.csv\nsample_modifiers:\n  derive:\n    attributes: [file]\n    sources: {s: '/data/{code}.fq'}\n",
        ),
        (
            "samples.csv",
            "sample_name,code,flag,note,file\n001,007,TRUE,,s\n002,010,FALSE,x,s\n",
        ),
    ];

    #[test]
    fn untyped_keeps_cells_as_text() {
        let (_, builder) = temp_pep("untyped", &CODES);
        let mut proj = builder.with_typed(false).build().unwrap();
        let expected = json!([
            {"sample_name": "001", "code": "007", "flag": "TRUE", "note": "", "file": "/data/007.fq"},
            {"sample_name": "002", "code": "010", "flag": "FALSE", "note": "x", "file": "/data/010.fq"},
        ]);
        assert_eq!(samples_as_json(&proj), expected);
        proj.reprocess().unwrap();
        assert_eq!(samples_as_json(&proj), expected);
    }

    #[test]
    fn typed_by_default() {
        let (_, builder) = temp_pep("typed", &CODES);
        let samples = samples_as_json(&builder.build().unwrap());
        assert_eq!(
            samples[0],
            json!({"sample_name": "001", "code": 7, "flag": true, "note": null, "file": "/data/7.fq"})
        );
    }

    #[test]
    fn derive_keeps_the_name_of_a_missing_column() {
        let (_, builder) = temp_pep(
            "derive_missing",
            &[
                (
                    "config.yaml",
                    "sample_table: samples.csv\nsample_modifiers:\n  derive:\n    attributes: [absent, file]\n    sources: {s: '/data/{nope}/{sample_name}'}\n",
                ),
                ("samples.csv", "sample_name,file\na,s\n"),
            ],
        );
        assert_eq!(
            samples_as_json(&builder.build().unwrap()),
            json!([{"sample_name": "a", "file": "/data/{nope}/a"}])
        );
    }

    /// Lists only where a table has rows for the sample; `b` is in the second table only.
    #[test]
    fn untyped_subsamples_match_peppy() {
        let (_, builder) = temp_pep(
            "subsamples",
            &[
                (
                    "config.yaml",
                    "sample_table: samples.csv\nsubsample_table: [reads.csv, notes.csv]\n\
                     sample_modifiers: {derive: {attributes: [file], sources: {s: '/d/{note}'}}}\n",
                ),
                (
                    "samples.csv",
                    "sample_name,read,file\na,own,s\nb,own,s\nc,own,s\n",
                ),
                ("reads.csv", "sample_name,read\na,r1\na,\n"),
                ("notes.csv", "sample_name,note\nb,n1\n"),
            ],
        );
        assert_eq!(
            samples_as_json(&builder.with_typed(false).build().unwrap()),
            json!([
                {"sample_name": "a", "read": ["r1"], "file": "/d/{note}", "subsample_name": ["0", "1"]},
                {"sample_name": "b", "read": "own", "note": ["n1"], "file": "/d/n1", "subsample_name": ["0"]},
                {"sample_name": "c", "read": "own", "file": "/d/{note}"},
            ])
        );
    }

    #[test]
    fn globs_expand_only_when_asked() {
        let (dir, _) = temp_pep(
            "globs",
            &[
                ("samples.csv", "sample_name,file\na,s\nb,s\nc,s\n"),
                ("a_2.txt", ""),
                ("a_1.txt", ""),
                ("b_1.txt", ""),
            ],
        );
        let dir = dir.display();
        let config = format!(
            "sample_table: samples.csv\nsample_modifiers:\n  derive:\n    attributes: [file]\n    sources: {{s: '{dir}/{{sample_name}}_*.txt'}}\n"
        );
        let build = |expand_globs| {
            let (_, builder) = temp_pep("globs", &[("config.yaml", &config)]);
            let builder = builder.with_typed(false).with_expand_globs(expand_globs);
            samples_as_json(&builder.build().unwrap())
        };
        let path = |file: &str| format!("{dir}/{file}");
        assert_eq!(build(false)[0]["file"], json!(path("a_*.txt")));

        let expanded = build(true);
        assert_eq!(
            expanded[0]["file"],
            json!([path("a_1.txt"), path("a_2.txt")])
        );
        assert_eq!(expanded[1]["file"], json!(path("b_1.txt")));
        assert_eq!(expanded[2]["file"], json!(path("c_*.txt")));
    }

    #[test]
    fn reprocess_with_a_new_numeric_index() {
        let files = [
            (
                "config.yaml",
                "sample_table: samples.csv\nsubsample_table: reads.csv\n",
            ),
            ("samples.csv", "sample_name,id\na,1\nb,2\n"),
            ("reads.csv", "sample_name,id,read\na,1,r1\na,1,r2\n"),
        ];
        let mut proj = temp_pep("new_index", &files).1.build().unwrap();
        let config = proj.config.as_mut().unwrap();
        config
            .set_raw_field("sample_table_index", json!("id"))
            .unwrap();
        proj.reprocess().unwrap();
        assert_eq!(samples_as_json(&proj)[0]["read"], json!(["r1", "r2"]));
    }

    #[test]
    fn reprocess_forgets_old_modifiers() {
        let mixed = "sample_table: samples.csv\nsample_modifiers:\n  imply:\n    \
                     - {if: {sample_name: a}, then: {g: m1}}\n    \
                     - {if: {sample_name: b}, then: {g: h}}\n";
        let files = [
            ("config.yaml", mixed),
            ("samples.csv", "sample_name\na\nb\n"),
        ];
        let mut proj = temp_pep("forget", &files)
            .1
            .with_typed(false)
            .build()
            .unwrap();
        let config = proj.config.as_mut().unwrap();
        config
            .set_raw_field("sample_modifiers", json!({"append": {"g": "only"}}))
            .unwrap();
        proj.reprocess().unwrap();
        assert_eq!(
            samples_as_json(&proj)[1],
            json!({"sample_name": "b", "g": "only"})
        );
    }

    #[test]
    fn sample_names_stay_text() {
        // `id` is a number column that becomes the sample name
        let config = "sample_table: samples.csv\nsubsample_table: reads.csv\n\
                      sample_modifiers: {duplicate: {id: sample_name}}\n";
        for (name, header) in [("names", "sample_name"), ("names_dup", "id")] {
            let samples = format!("{header},lane\n1,1\n2,2\n");
            let files = [
                ("config.yaml", config),
                ("samples.csv", samples.as_str()),
                ("reads.csv", "sample_name,read\n1,7\n1,8\n"),
            ];
            let proj = temp_pep(name, &files).1.build().unwrap();
            let sample = proj.get_sample("1").unwrap().unwrap();
            assert_eq!(sample["sample_name"], AnyValue::String("1"));
            assert_eq!(sample["lane"], AnyValue::Int64(1));
            let reads = AnyValue::List(Series::new("".into(), [7i64, 8]));
            assert_eq!(sample["read"], reads);
        }
    }

    #[test]
    fn tsv_tables_load() {
        let (dir, builder) = temp_pep(
            "tsv",
            &[
                (
                    "config.yaml",
                    "sample_table: samples.tsv\nsubsample_table: reads.tsv\n",
                ),
                ("samples.tsv", "sample_name\tnote\n007\ta,b\n"),
                ("reads.tsv", "sample_name\tread\n007\tr1\n007\tr2\n"),
            ],
        );
        assert_eq!(
            samples_as_json(&builder.build().unwrap()),
            json!([{"sample_name": "007", "note": "a,b", "read": ["r1", "r2"]}])
        );
        let table = Project::from_csv(dir.join("samples.tsv")).unwrap();
        assert_eq!(
            samples_as_json(&table.build().unwrap()),
            json!([{"sample_name": "007", "note": "a,b"}])
        );
    }

    #[test]
    fn imply_can_change_the_column_it_tests() {
        let (_, builder) = temp_pep(
            "imply_self",
            &[
                (
                    "config.yaml",
                    "sample_table: samples.csv\nsample_modifiers:\n  imply:\n  - if: {org: human}\n    then: {org: hs, genome: hg38}\n",
                ),
                ("samples.csv", "sample_name,org\na,human\nb,mouse\n"),
            ],
        );
        assert_eq!(
            samples_as_json(&builder.build().unwrap()),
            json!([
                {"sample_name": "a", "org": "hs", "genome": "hg38"},
                {"sample_name": "b", "org": "mouse", "genome": null},
            ])
        );
    }

    #[test]
    fn untyped_append_keeps_existing_values() {
        let files = [
            (
                "config.yaml",
                "sample_table: samples.csv\nsample_modifiers:\n  append: {org: human}\n",
            ),
            ("samples.csv", "sample_name,org\na,mouse\n"),
        ];
        let org = |typed| {
            let (_, builder) = temp_pep("append_existing", &files);
            samples_as_json(&builder.with_typed(typed).build().unwrap())[0]["org"].clone()
        };
        assert_eq!(org(false), "mouse");
        assert_eq!(org(true), "human");
    }

    #[test]
    fn modifiers_can_set_lists() {
        let files = [
            (
                "config.yaml",
                "sample_table: samples.csv\nsample_modifiers:\n  append: {tools: [bwa]}\n  imply:\n  - {if: {sample_name: b}, then: {genome: [m1, m2]}}\n  - {if: {sample_name: a}, then: {genome: h1}}\n",
            ),
            ("samples.csv", "sample_name\na\nb\n"),
        ];
        let samples = |typed| {
            let (_, builder) = temp_pep("modifier_lists", &files);
            samples_as_json(&builder.with_typed(typed).build().unwrap())
        };
        // `h1` shares its column with a list, so it becomes a list of one
        assert_eq!(
            samples(true),
            json!([
                {"sample_name": "a", "tools": ["bwa"], "genome": ["h1"]},
                {"sample_name": "b", "tools": ["bwa"], "genome": ["m1", "m2"]},
            ])
        );
        // peppy keeps it a single value
        assert_eq!(samples(false)[0]["genome"], "h1");
        assert_eq!(samples(false)[0]["tools"], json!(["bwa"]));
    }

    #[test]
    fn modifiers_keep_numbers_and_booleans() {
        let files = [
            (
                "config.yaml",
                "sample_table: samples.csv\nsample_modifiers:\n  append: {n: 5, paired: true}\n  imply:\n  - if: {lane: [1, 2]}\n    then: {size: 2700000000}\n",
            ),
            ("samples.csv", "sample_name,lane\na,1\nb,3\n"),
        ];
        for typed in [true, false] {
            let (_, builder) = temp_pep("modifier_types", &files);
            let samples = samples_as_json(&builder.with_typed(typed).build().unwrap());
            assert_eq!(samples[0]["n"], 5);
            assert_eq!(samples[0]["paired"], true);
            assert_eq!(samples[0]["size"], 2700000000_i64);
            assert!(samples[1].get("size").is_none_or(|size| size.is_null()));
        }
    }

    #[test]
    fn configs_peppy_accepts_load() {
        let (_, builder) = temp_pep(
            "loose",
            &[
                (
                    "config.yaml",
                    "description: 1.5\nsample_table: samples.csv\nsample_modifiers:\n  remove: [absent]\n  duplicate: {absent: copy}\n",
                ),
                ("samples.csv", "sample_name\na\n"),
            ],
        );
        let proj = builder.build().unwrap();
        assert_eq!(proj.get_pep_version(), "2.1.0");
        assert_eq!(proj.get_description().as_deref(), Some("1.5"));
        assert_eq!(samples_as_json(&proj), json!([{"sample_name": "a"}]));

        let (_, builder) = temp_pep(
            "no_table",
            &[("config.yaml", "sample_modifiers:\n  append: {k: v}\n")],
        );
        assert!(builder.build().unwrap().is_empty());
    }
}
