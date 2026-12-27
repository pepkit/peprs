use std::path::Path;

use peprs_core::project::Project;
use peprs_core::utils::any_value_to_json;
use serde_json::Value;
use tracing::warn;

use crate::error::{EidoError, MissingFile, Result, ValidationError};
use crate::schema::EidoSchema;

/// Validate samples against the schema using a structural pre-check
/// followed by per-sample JSON Schema validation.
pub fn validate_samples(project: &Project, schema: &EidoSchema) -> Result<()> {
    let mut errors = Vec::new();

    // Validate against imported schemas first
    for import in &schema.imports {
        if let Err(EidoError::Validation(import_errors)) = validate_samples(project, import) {
            errors.extend(import_errors);
        }
    }

    let Some(sample_schema) = &schema.sample_schema else {
        return if errors.is_empty() {
            Ok(())
        } else {
            Err(EidoError::Validation(errors))
        };
    };

    // Strategy B: Structural pre-check
    if let Err(structural_errors) = structural_precheck(project, sample_schema) {
        errors.extend(structural_errors);
    }

    // Strategy A: Per-sample JSON Schema validation
    let validator = jsonschema::validator_for(sample_schema)
        .map_err(|e| EidoError::SchemaCompile(format!("Failed to compile sample schema: {e}")))?;

    // Use Project.to_json_string() to bulk-convert samples to JSON
    let json_str = project
        .to_json_string()
        .map_err(|e| EidoError::Project(e))?;
    let samples_json: Vec<Value> = serde_json::from_str(&json_str)?;

    let sample_index = &project.sample_table_index;

    for sample_value in &samples_json {
        let sample_name = sample_value
            .get(sample_index)
            .and_then(|v| v.as_str())
            .unwrap_or("<unknown>")
            .to_string();

        for error in validator.iter_errors(sample_value) {
            errors.push(ValidationError {
                path: error.instance_path.to_string(),
                message: format_schema_error(&error, sample_schema),
                sample_name: Some(sample_name.clone()),
            });
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(EidoError::Validation(errors))
    }
}

/// Validate project-level config against the schema.
pub fn validate_project(project: &Project, schema: &EidoSchema) -> Result<()> {
    let mut errors = Vec::new();

    // Validate against imported schemas first
    for import in &schema.imports {
        if let Err(EidoError::Validation(import_errors)) = validate_project(project, import) {
            errors.extend(import_errors);
        }
    }

    let Some(project_schema) = &schema.project_schema else {
        return if errors.is_empty() {
            Ok(())
        } else {
            Err(EidoError::Validation(errors))
        };
    };

    // Use ProjectConfig.raw directly — already a serde_json::Value
    let config_value = match &project.config {
        Some(cfg) => match &cfg.raw {
            Some(raw) => raw.clone(),
            None => Value::Object(serde_json::Map::new()),
        },
        None => Value::Object(serde_json::Map::new()),
    };

    let validator = jsonschema::validator_for(project_schema)
        .map_err(|e| EidoError::SchemaCompile(format!("Failed to compile project schema: {e}")))?;

    for error in validator.iter_errors(&config_value) {
        errors.push(ValidationError {
            path: error.instance_path.to_string(),
            message: format_schema_error(&error, project_schema),
            sample_name: None,
        });
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(EidoError::Validation(errors))
    }
}

/// Validate that tangible file attributes point to existing files.
pub fn validate_input_files(project: &Project, schema: &EidoSchema) -> Result<()> {
    if schema.tangible.is_empty() {
        return Ok(());
    }

    let mut missing = Vec::new();
    let sample_index = &project.sample_table_index;

    // Use iter_samples() + any_value_to_json for per-sample file path checking
    for sample in project.iter_samples() {
        let sample_name = sample
            .get(sample_index)
            .map(|v| any_value_to_json(v.clone()))
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_else(|| "<unknown>".to_string());

        for attr in &schema.tangible {
            let Some(value) = sample.get(attr) else {
                missing.push(MissingFile {
                    sample_name: sample_name.clone(),
                    attribute: attr.clone(),
                    path: "<attribute not found>".to_string(),
                });
                continue;
            };

            let json_val = any_value_to_json(value.clone());
            let paths: Vec<&str> = match &json_val {
                Value::String(s) => vec![s.as_str()],
                Value::Array(arr) => arr.iter().filter_map(|v| v.as_str()).collect(),
                _ => continue,
            };

            for p in paths {
                if p.is_empty() || p == "null" {
                    missing.push(MissingFile {
                        sample_name: sample_name.clone(),
                        attribute: attr.clone(),
                        path: "<empty>".to_string(),
                    });
                } else if !Path::new(p).exists() {
                    missing.push(MissingFile {
                        sample_name: sample_name.clone(),
                        attribute: attr.clone(),
                        path: p.to_string(),
                    });
                }
            }
        }
    }

    // Check optional files — just warn, don't error
    for sample in project.iter_samples() {
        let sample_name = sample
            .get(sample_index)
            .map(|v| any_value_to_json(v.clone()))
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_else(|| "<unknown>".to_string());

        for attr in &schema.files {
            // Skip if also in tangible (already checked)
            if schema.tangible.contains(attr) {
                continue;
            }
            if let Some(value) = sample.get(attr) {
                let json_val = any_value_to_json(value.clone());
                let paths: Vec<&str> = match &json_val {
                    Value::String(s) => vec![s.as_str()],
                    Value::Array(arr) => arr.iter().filter_map(|v| v.as_str()).collect(),
                    _ => continue,
                };
                for p in paths {
                    if !p.is_empty() && p != "null" && !Path::new(p).exists() {
                        warn!(
                            sample = sample_name,
                            attribute = attr,
                            path = p,
                            "Optional file attribute points to non-existent file"
                        );
                    }
                }
            }
        }
    }

    if missing.is_empty() {
        Ok(())
    } else {
        Err(EidoError::MissingFiles(missing))
    }
}

/// Validate a single sample (as a JSON value) against the schema's sample schema.
pub fn validate_single_sample(
    sample: &Value,
    schema: &EidoSchema,
    sample_name: &str,
) -> Result<()> {
    let mut errors = Vec::new();

    // Validate against imported schemas first
    for import in &schema.imports {
        if let Err(EidoError::Validation(import_errors)) =
            validate_single_sample(sample, import, sample_name)
        {
            errors.extend(import_errors);
        }
    }

    let Some(sample_schema) = &schema.sample_schema else {
        return if errors.is_empty() {
            Ok(())
        } else {
            Err(EidoError::Validation(errors))
        };
    };

    let validator = jsonschema::validator_for(sample_schema)
        .map_err(|e| EidoError::SchemaCompile(format!("Failed to compile sample schema: {e}")))?;

    for error in validator.iter_errors(sample) {
        errors.push(ValidationError {
            path: error.instance_path.to_string(),
            message: format_schema_error(&error, sample_schema),
            sample_name: Some(sample_name.to_string()),
        });
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(EidoError::Validation(errors))
    }
}

/// Format a jsonschema validation error with improved messages for `anyOf` failures.
///
/// When a value fails `anyOf` validation (common with Pydantic `Optional[T]` schemas),
/// the default message is unhelpful ("is not valid under any of the schemas listed in the
/// 'anyOf' keyword").  This function navigates the schema to extract the expected types
/// and shows them alongside the actual type of the failing value.
fn format_schema_error(error: &jsonschema::ValidationError, schema: &Value) -> String {
    use jsonschema::error::ValidationErrorKind;

    if !matches!(error.kind, ValidationErrorKind::AnyOf) {
        return error.to_string();
    }

    // schema_path points to e.g. "/properties/protocol/anyOf" — navigate to the parent
    // property node to find the anyOf array.
    let schema_path = error.schema_path.to_string();
    if let Some(any_of_node) = navigate_json_pointer(schema, &schema_path) {
        if let Some(variants) = any_of_node.as_array() {
            let actual = json_type_name(&error.instance);
            let field = error.instance_path.to_string();
            let field_label = if field.is_empty() {
                String::new()
            } else {
                format!(" at '{field}'")
            };

            // If a variant matches the actual type but still rejected the value, the
            // failure is due to that variant's own constraint (enum, pattern, ...), not
            // a type mismatch. Report the real constraint.
            for variant in variants {
                if variant.get("type").and_then(|t| t.as_str()) == Some(actual) {
                    if let Some(msg) = describe_constraint_violation(variant, &field_label) {
                        return msg;
                    }
                }
            }

            let expected: Vec<&str> = variants
                .iter()
                .filter_map(|v| v.get("type").and_then(|t| t.as_str()))
                .collect();
            if !expected.is_empty() {
                return format!(
                    "type mismatch{field_label}: got {actual}, expected {}",
                    expected.join(" or ")
                );
            }
        }
    }

    // Fallback to default message if we can't extract better info
    error.to_string()
}

/// Describe why a same-typed anyOf variant rejected the value, based on its constraint
/// keywords. Returns None if the variant carries no recognized constraint.
fn describe_constraint_violation(variant: &Value, field_label: &str) -> Option<String> {
    if let Some(vals) = variant.get("enum").and_then(|e| e.as_array()) {
        let allowed: Vec<String> = vals.iter().map(render_constraint_value).collect();
        return Some(format!(
            "invalid value{field_label}: must be one of: {}",
            allowed.join(", ")
        ));
    }
    if let Some(p) = variant.get("pattern").and_then(|p| p.as_str()) {
        return Some(format!(
            "invalid value{field_label}: must match pattern {p}"
        ));
    }
    if let Some(f) = variant.get("format").and_then(|f| f.as_str()) {
        return Some(format!("invalid value{field_label}: must be a valid {f}"));
    }
    match (
        variant.get("minLength").and_then(|v| v.as_u64()),
        variant.get("maxLength").and_then(|v| v.as_u64()),
    ) {
        (Some(min), Some(max)) => {
            return Some(format!(
                "invalid value{field_label}: length must be between {min} and {max}"
            ));
        }
        (Some(min), None) => {
            return Some(format!(
                "invalid value{field_label}: length must be at least {min}"
            ));
        }
        (None, Some(max)) => {
            return Some(format!(
                "invalid value{field_label}: length must be at most {max}"
            ));
        }
        (None, None) => {}
    }
    match (variant.get("minimum"), variant.get("maximum")) {
        (Some(min), Some(max)) => Some(format!(
            "invalid value{field_label}: must be between {min} and {max}"
        )),
        (Some(min), None) => Some(format!("invalid value{field_label}: must be >= {min}")),
        (None, Some(max)) => Some(format!("invalid value{field_label}: must be <= {max}")),
        (None, None) => None,
    }
}

/// Render a constraint value: bare string for strings, JSON form otherwise.
fn render_constraint_value(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Return the JSON type name of a serde_json::Value.
fn json_type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(n) => {
            if n.is_f64() && n.as_i64().is_none() {
                "number"
            } else {
                "integer"
            }
        }
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// Navigate a JSON value by a JSON Pointer string (e.g. "/properties/protocol/anyOf").
fn navigate_json_pointer<'a>(root: &'a Value, pointer: &str) -> Option<&'a Value> {
    let segments: Vec<&str> = pointer.split('/').filter(|s| !s.is_empty()).collect();
    let mut current = root;
    for segment in &segments {
        current = current.get(*segment)?;
    }
    Some(current)
}

/// Structural pre-check: compare DataFrame schema against JSON Schema.
fn structural_precheck(
    project: &Project,
    sample_schema: &Value,
) -> std::result::Result<(), Vec<ValidationError>> {
    let Some(properties) = sample_schema.get("properties") else {
        return Ok(());
    };

    let mut expected_fields = Vec::new();
    if let Some(properties) = unwrap_any_of_properties(properties).as_object() {
        for (name, property) in properties {
            let Some(dtype) = expected_dtype(property) else {
                // Per-sample validation will still catch issues.
                warn!(property = %name, "unknown type in schema, skipping structural pre-check");
                return Ok(());
            };
            expected_fields.push((name.clone(), dtype));
        }
    }

    let df_schema = project.samples.schema();
    let mut errors = Vec::new();

    // Check required columns exist
    if let Some(required) = sample_schema.get("required").and_then(|r| r.as_array()) {
        for req in required {
            if let Some(col_name) = req.as_str() {
                if df_schema.get(col_name).is_none() {
                    errors.push(ValidationError {
                        path: format!("/properties/{col_name}"),
                        message: format!(
                            "Required column '{col_name}' is missing from sample table"
                        ),
                        sample_name: None,
                    });
                }
            }
        }
    }

    // Check type compatibility for columns that exist in both
    // expected_fields is Vec<(field_name: String, dtype_string: String)>
    for (field_name, expected_dtype_str) in &expected_fields {
        if let Some(df_dtype) = df_schema.get(field_name.as_str()) {
            if !dtype_str_compatible(df_dtype, expected_dtype_str) {
                errors.push(ValidationError {
                    path: format!("/properties/{field_name}"),
                    message: format!(
                        "Column '{field_name}' has type {:?} but schema expects {expected_dtype_str}",
                        df_dtype,
                    ),
                    sample_name: None,
                });
            }
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Unwrap anyOf wrappers we added during preprocessing so the bridge sees plain types.
fn unwrap_any_of_properties(properties: &Value) -> Value {
    let Some(obj) = properties.as_object() else {
        return properties.clone();
    };

    let mut result = serde_json::Map::new();
    for (key, value) in obj {
        if let Some(any_of) = value.get("anyOf").and_then(|a| a.as_array()) {
            // Take the first variant (the scalar one)
            if let Some(first) = any_of.first() {
                result.insert(key.clone(), first.clone());
                continue;
            }
        }
        result.insert(key.clone(), value.clone());
    }
    Value::Object(result)
}

/// Name the Polars type a JSON Schema property describes, such as `Int64` or `List[String]`.
/// A property without a single type counts as text. `None` means the type is not a JSON
/// Schema type.
fn expected_dtype(property: &Value) -> Option<String> {
    let dtype = match property.get("type").and_then(Value::as_str) {
        None | Some("string") => "String".to_string(),
        Some("integer") => "Int64".to_string(),
        Some("number") => "Float64".to_string(),
        Some("boolean") => "Boolean".to_string(),
        Some("null") => "Null".to_string(),
        Some("array") => match property.get("items") {
            Some(items) => format!("List[{}]", expected_dtype(items)?),
            None => "List".to_string(),
        },
        Some("object") => match property.get("properties").and_then(Value::as_object) {
            Some(fields) => {
                let fields = fields
                    .iter()
                    .map(|(name, field)| Some(format!("{name}:{}", expected_dtype(field)?)))
                    .collect::<Option<Vec<_>>>()?;
                format!("Struct[{}]", fields.join(","))
            }
            None => "Struct".to_string(),
        },
        Some(_) => return None,
    };
    Some(dtype)
}

/// Check if a Polars DataType is compatible with a type named by [`expected_dtype`].
/// We're lenient: e.g., any integer type is compatible with "Int64", String is always compatible.
fn dtype_str_compatible(actual: &polars::prelude::DataType, expected_str: &str) -> bool {
    use polars::prelude::DataType;

    let actual_str = format!("{actual:?}");
    if actual_str == expected_str {
        return true;
    }

    // String is always compatible (CSV data is often all strings)
    if matches!(actual, DataType::String) || expected_str == "String" {
        return true;
    }

    // List types: Polars Debug prints List(T) but `expected_dtype` gives List[T]
    if let DataType::List(inner) = actual {
        if let Some(inner_expected) = expected_str
            .strip_prefix("List[")
            .and_then(|s| s.strip_suffix(']'))
        {
            return dtype_str_compatible(inner, inner_expected);
        }
    }

    let is_actual_int = matches!(
        actual,
        DataType::Int8
            | DataType::Int16
            | DataType::Int32
            | DataType::Int64
            | DataType::UInt8
            | DataType::UInt16
            | DataType::UInt32
            | DataType::UInt64
    );
    let is_actual_float = matches!(actual, DataType::Float32 | DataType::Float64);
    let is_expected_int = matches!(
        expected_str,
        "Int8" | "Int16" | "Int32" | "Int64" | "UInt8" | "UInt16" | "UInt32" | "UInt64"
    );
    let is_expected_float = matches!(expected_str, "Float32" | "Float64");

    // All numeric types are compatible with each other
    if (is_actual_int || is_actual_float) && (is_expected_int || is_expected_float) {
        return true;
    }

    false
}
