///
/// Default PEP specification version.
///
pub const DEFAULT_PEP_VERSION: &str = "2.1.0";
///
/// Default column name used to index the sample table.
///
pub const DEFAULT_SAMPLE_TABLE_INDEX: &str = "sample_name";
///
/// Default column name used to index subsample tables.
///
pub const DEFAULT_SUBSAMPLE_TABLE_INDEX: &str = "subsample_name";

///
/// Top-level PEP config keys.
///
/// These are the canonical key names used in a PEP project config (and must
/// match the `ProjectConfig` serde field names). Use these constants instead of
/// hardcoding the strings so key names stay consistent across the codebase.
///
pub const PEP_VERSION_KEY: &str = "pep_version";
pub const NAME_KEY: &str = "name";
pub const DESCRIPTION_KEY: &str = "description";
pub const SAMPLE_TABLE_KEY: &str = "sample_table";
pub const SUBSAMPLE_TABLE_KEY: &str = "subsample_table";
pub const SAMPLE_TABLE_INDEX_KEY: &str = "sample_table_index";
pub const SUBSAMPLE_TABLE_INDEX_KEY: &str = "subsample_table_index";
pub const SAMPLE_MODIFIERS_KEY: &str = "sample_modifiers";
pub const PROJECT_MODIFIERS_KEY: &str = "project_modifiers";
