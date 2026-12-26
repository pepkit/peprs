use crate::error::Result;
use indexmap::IndexMap;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

///
/// Deserialize a `subsample_table_index` that may be either a single string
/// or a sequence of strings, normalizing both to `Option<Vec<String>>`.
///
fn deserialize_string_or_vec<'de, D>(
    deserializer: D,
) -> std::result::Result<Option<Vec<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    let opt = Option::<SubsampleTableIndex>::deserialize(deserializer)?;
    Ok(opt.map(|val| match val {
        SubsampleTableIndex::Single(s) => vec![s],
        SubsampleTableIndex::Multiple(v) => v,
    }))
}

///
/// Normalize a `subsample_table_index` JSON value that may be a single string
/// or a sequence of strings into `Option<Vec<String>>`.
///
/// # Arguments
///
/// * `value` - The JSON value to normalize.
///
/// # Returns
///
/// `Some(Vec<String>)` for a string or list, `None` for JSON null, or an error
/// if the value is neither.
///
fn normalize_subsample_table_index(value: Value) -> Result<Option<Vec<String>>> {
    let opt: Option<SubsampleTableIndex> = serde_json::from_value(value)?;
    Ok(opt.map(|val| match val {
        SubsampleTableIndex::Single(s) => vec![s],
        SubsampleTableIndex::Multiple(v) => v,
    }))
}

use crate::consts::{
    DEFAULT_PEP_VERSION, DESCRIPTION_KEY, NAME_KEY, PEP_VERSION_KEY, PROJECT_MODIFIERS_KEY,
    SAMPLE_MODIFIERS_KEY, SAMPLE_TABLE_INDEX_KEY, SAMPLE_TABLE_KEY, SUBSAMPLE_TABLE_INDEX_KEY,
    SUBSAMPLE_TABLE_KEY,
};

fn default_pep_version() -> String {
    DEFAULT_PEP_VERSION.to_string()
}

///
/// Deserialize a description, turning a number or other non-text value into text.
///
fn deserialize_description<'de, D>(deserializer: D) -> std::result::Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(match Value::deserialize(deserializer)? {
        Value::Null => None,
        Value::String(text) => Some(text),
        other => Some(other.to_string()),
    })
}

///
/// A sample modifier sets a single value per sample, so its value must be a scalar.
/// A string is used as-is; a number or boolean is accepted and stored as text. A
/// list (or map) is rejected with a clear message instead of serde's cryptic
/// "invalid type: sequence, expected a string": multi-value attributes belong in a
/// subsample table, which keeps column types stable and processing cheap on large
/// tables.
///
fn modifier_value_to_string<E>(key: &str, value: Value) -> std::result::Result<String, E>
where
    E: serde::de::Error,
{
    match value {
        Value::String(text) => Ok(text),
        Value::Number(number) => Ok(number.to_string()),
        Value::Bool(boolean) => Ok(boolean.to_string()),
        Value::Array(_) => Err(E::custom(format!(
            "sample modifier '{key}' cannot be a list; a modifier sets one value per sample. \
             Put multi-value attributes in a subsample table instead."
        ))),
        Value::Object(_) => Err(E::custom(format!(
            "sample modifier '{key}' cannot be a map; a modifier sets one value per sample."
        ))),
        Value::Null => Err(E::custom(format!("sample modifier '{key}' has no value."))),
    }
}

///
/// Deserialize a map of sample-modifier values (e.g. `append`/`then`), rejecting
/// list values via [`modifier_value_to_string`].
///
fn deserialize_modifier_map<'de, D>(
    deserializer: D,
) -> std::result::Result<IndexMap<String, String>, D::Error>
where
    D: Deserializer<'de>,
{
    IndexMap::<String, Value>::deserialize(deserializer)?
        .into_iter()
        .map(|(key, value)| modifier_value_to_string(&key, value).map(|text| (key, text)))
        .collect()
}

///
/// Like [`deserialize_modifier_map`], for an optional field such as `append`.
///
fn deserialize_opt_modifier_map<'de, D>(
    deserializer: D,
) -> std::result::Result<Option<IndexMap<String, String>>, D::Error>
where
    D: Deserializer<'de>,
{
    Option::<IndexMap<String, Value>>::deserialize(deserializer)?
        .map(|raw| {
            raw.into_iter()
                .map(|(key, value)| modifier_value_to_string(&key, value).map(|text| (key, text)))
                .collect()
        })
        .transpose()
}

///
/// Top-level PEP project configuration parsed from a YAML file.
///
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ProjectConfig {
    #[serde(default = "default_pep_version")]
    pub pep_version: String,
    pub name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_description")]
    pub description: Option<String>,
    pub sample_table: Option<String>,
    pub subsample_table: Option<SubsampleTable>,
    pub sample_table_index: Option<String>,
    #[serde(default, deserialize_with = "deserialize_string_or_vec")]
    pub subsample_table_index: Option<Vec<String>>,
    pub sample_modifiers: Option<SampleModifiers>,
    pub project_modifiers: Option<ProjectModifiers>,
    pub raw: Option<Value>,
}

///
/// Path(s) to subsample table(s) — either a single path or multiple.
///
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(untagged)]
pub enum SubsampleTable {
    Single(String),
    Multiple(Vec<String>),
}

///
/// Index column name(s) for subsample tables — single or multiple.
///
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(untagged)]
pub enum SubsampleTableIndex {
    Single(String),
    Multiple(Vec<String>),
}

///
/// Sample-level modifiers: remove, append, duplicate, imply, derive.
///
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SampleModifiers {
    pub remove: Option<Vec<String>>,
    #[serde(default, deserialize_with = "deserialize_opt_modifier_map")]
    pub append: Option<IndexMap<String, String>>,
    pub duplicate: Option<IndexMap<String, String>>,
    pub imply: Option<Vec<ImplyRule>>,
    pub derive: Option<DeriveRule>,
}

///
/// A conditional rule: if a column matches a value, set other columns.
///
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ImplyRule {
    #[serde(rename = "if")]
    pub if_condition: HashMap<String, ImplyCondition>,
    #[serde(rename = "then", deserialize_with = "deserialize_modifier_map")]
    pub then_action: IndexMap<String, String>,
}

///
/// Condition value(s) for an imply rule — single value or list.
///
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(untagged)]
pub enum ImplyCondition {
    Single(String),
    Multiple(Vec<String>),
}

///
/// Rule for deriving new column values from template strings.
///
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct DeriveRule {
    pub attributes: Vec<String>,
    pub sources: HashMap<String, String>,
}

///
/// Project-level modifiers: imports and amendments.
///
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ProjectModifiers {
    pub import: Option<Vec<String>>,
    pub amend: Option<HashMap<String, AmendVariant>>,
}

///
/// A named amendment variant that can override config sections.
///
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AmendVariant {
    pub sample_table: Option<String>,
    pub subsample_table: Option<SubsampleTable>,
    pub sample_table_index: Option<String>,
    pub subsample_table_index: Option<SubsampleTableIndex>,
    pub sample_modifiers: Option<SampleModifiers>,
    pub project_modifiers: Option<ProjectModifiers>,
}

impl ProjectConfig {
    ///
    /// Apply an amendment to the project configuration
    /// given an amend variant.
    ///
    /// # Arguments
    ///
    /// * `amendment` - The amendment variant to apply.
    ///
    /// # Returns
    ///
    /// The modified `ProjectConfig` with amendment fields overridden.
    ///
    pub fn with_amendment(mut self, amendment: AmendVariant) -> Self {
        if let Some(val) = amendment.sample_table {
            self.sample_table = Some(val);
        }
        if let Some(val) = amendment.subsample_table {
            self.subsample_table = Some(val);
        }
        if let Some(val) = amendment.sample_table_index {
            self.sample_table_index = Some(val);
        }
        if let Some(val) = amendment.subsample_table_index {
            self.subsample_table_index = Some(match val {
                SubsampleTableIndex::Single(s) => vec![s],
                SubsampleTableIndex::Multiple(v) => v,
            });
        }
        if let Some(val) = amendment.sample_modifiers {
            self.sample_modifiers = Some(val);
        }
        if let Some(val) = amendment.project_modifiers {
            self.project_modifiers = Some(val);
        }

        self
    }

    ///
    /// Merge the current project configuration with another one.
    /// Useful for import project modifiers.
    ///
    /// # Arguments
    ///
    /// * `other` - The config to merge in. Non-`None` fields override `self`.
    ///
    /// # Returns
    ///
    /// The merged `ProjectConfig`.
    ///
    pub fn with_merge(mut self, other: ProjectConfig) -> Self {
        // the `pep_version` is a required field, so we always take the value from `other`.
        self.pep_version = other.pep_version;

        // for all optional fields, we only overwrite if `other` has a value.
        if other.sample_table.is_some() {
            self.sample_table = other.sample_table;
        }
        if other.subsample_table.is_some() {
            self.subsample_table = other.subsample_table;
        }
        if other.sample_table_index.is_some() {
            self.sample_table_index = other.sample_table_index;
        }
        if other.subsample_table_index.is_some() {
            self.subsample_table_index = other.subsample_table_index;
        }
        if other.sample_modifiers.is_some() {
            self.sample_modifiers = other.sample_modifiers;
        }
        if other.project_modifiers.is_some() {
            self.project_modifiers = other.project_modifiers;
        }

        self
    }
}

impl Default for ProjectConfig {
    fn default() -> Self {
        Self {
            pep_version: default_pep_version(),
            name: None,
            description: None,
            sample_table: None,
            subsample_table: None,
            sample_table_index: None,
            subsample_table_index: None,
            sample_modifiers: None,
            project_modifiers: None,
            raw: None,
        }
    }
}

impl ProjectConfig {
    pub fn get_raw_config(
        &self,
        sample_table: Option<&str>,
        subsample_table: Option<Vec<&str>>,
    ) -> Option<Value> {
        if let Some(raw) = &self.raw {
            let mut config = raw.clone();
            config[NAME_KEY] = Value::String(self.name.clone().unwrap_or_default());
            config[DESCRIPTION_KEY] = Value::String(self.description.clone().unwrap_or_default());
            config[PEP_VERSION_KEY] = Value::String(self.pep_version.clone());

            if let Some(val) = sample_table {
                config[SAMPLE_TABLE_KEY] = Value::String(val.to_string());
            }
            if let Some(val) = subsample_table {
                config[SUBSAMPLE_TABLE_KEY] = serde_json::json!(val);
            }

            return Some(config);
        }
        None
    }

    ///
    /// Save the config as a YAML file.
    ///
    /// # Arguments
    ///
    /// * `path` - Destination file path.
    /// * `sample_table` - Optional sample table filename to embed in config.
    /// * `subsample_table` - Optional subsample table filenames to embed in config.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success, or an error if serialization/IO fails.
    ///
    pub fn save_yaml<P: AsRef<Path>>(
        &self,
        path: P,
        sample_table: Option<&str>,
        subsample_table: Option<Vec<&str>>,
    ) -> Result<()> {
        let new_config = self.get_raw_config(sample_table, subsample_table);
        if let Some(config) = new_config {
            let file = std::fs::File::create(path.as_ref())?;
            serde_yaml::to_writer(file, &config)?;
        }
        Ok(())
    }

    ///
    /// Set a top-level config field from a JSON value.
    ///
    /// Updates the `raw` config map (the source of truth for serialization) and
    /// mirrors known structural keys into their typed fields, so a subsequent
    /// [`Project::reprocess`](crate::project::Project::reprocess) honors the
    /// change. Unknown keys are stored in `raw` only.
    ///
    /// # Arguments
    ///
    /// * `key` - Top-level config key.
    /// * `value` - New JSON value for the key.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success, or an error if the value cannot be parsed into the
    /// corresponding typed field.
    ///
    pub fn set_raw_field(&mut self, key: &str, value: Value) -> Result<()> {
        // ensure `raw` exists as a JSON object
        if !matches!(self.raw, Some(Value::Object(_))) {
            self.raw = Some(Value::Object(serde_json::Map::new()));
        }

        // mirror known structural keys into their typed fields so that
        // reprocessing honors edits made through this method
        match key {
            PEP_VERSION_KEY => {
                if let Some(version) = serde_json::from_value::<Option<String>>(value.clone())? {
                    self.pep_version = version;
                }
            }
            NAME_KEY => self.name = serde_json::from_value(value.clone())?,
            DESCRIPTION_KEY => self.description = serde_json::from_value(value.clone())?,
            SAMPLE_TABLE_KEY => self.sample_table = serde_json::from_value(value.clone())?,
            SUBSAMPLE_TABLE_KEY => self.subsample_table = serde_json::from_value(value.clone())?,
            SAMPLE_TABLE_INDEX_KEY => {
                self.sample_table_index = serde_json::from_value(value.clone())?
            }
            SUBSAMPLE_TABLE_INDEX_KEY => {
                self.subsample_table_index = normalize_subsample_table_index(value.clone())?;
            }
            SAMPLE_MODIFIERS_KEY => self.sample_modifiers = serde_json::from_value(value.clone())?,
            PROJECT_MODIFIERS_KEY => {
                self.project_modifiers = serde_json::from_value(value.clone())?
            }
            _ => {}
        }

        if let Some(Value::Object(map)) = self.raw.as_mut() {
            map.insert(key.to_string(), value);
        }
        Ok(())
    }

    ///
    /// Remove a top-level config field.
    ///
    /// Removes the key from the `raw` config map and clears the corresponding
    /// typed field for known structural keys.
    ///
    /// # Arguments
    ///
    /// * `key` - Top-level config key to remove.
    ///
    pub fn remove_raw_field(&mut self, key: &str) {
        if let Some(Value::Object(map)) = self.raw.as_mut() {
            map.remove(key);
        }
        match key {
            NAME_KEY => self.name = None,
            DESCRIPTION_KEY => self.description = None,
            SAMPLE_TABLE_KEY => self.sample_table = None,
            SUBSAMPLE_TABLE_KEY => self.subsample_table = None,
            SAMPLE_TABLE_INDEX_KEY => self.sample_table_index = None,
            SUBSAMPLE_TABLE_INDEX_KEY => self.subsample_table_index = None,
            SAMPLE_MODIFIERS_KEY => self.sample_modifiers = None,
            PROJECT_MODIFIERS_KEY => self.project_modifiers = None,
            _ => {}
        }
    }
}

///
/// Converts the raw config to a JSON [`Value`].
///
/// # Arguments
///
/// * `config` - The project config to convert.
///
/// # Returns
///
/// The raw config as a JSON `Value`, or an error if serialization fails.
///
pub fn config_to_value(config: &ProjectConfig) -> Result<Value> {
    Ok(serde_json::to_value(&config.raw)?)
}
