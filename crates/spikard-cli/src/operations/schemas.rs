//! JSON schemas of the documents that `--format json` prints and the MCP tools return.
//!
//! They are published in `docs/cli/schemas`. A test compares the published files with these types.

use super::project_file::ProjectConfig;
use super::{
    AsyncApiValidationSummary, DoctorReport, ErrorDocument, ErrorExplanation, FeatureSummary, GenerationResult,
    InitResult, ToolExport, ValidationResult,
};
use rmcp::schemars::{JsonSchema, Schema, generate::SchemaSettings};

/// Every published schema with its name. [`Operation::schema`](super::Operation::schema) refers to the names;
/// `error` describes the document of a failure.
#[must_use]
pub fn published() -> [(&'static str, Schema); 9] {
    [
        ("asyncapi-validation", schema_of::<AsyncApiValidationSummary>()),
        ("doctor", schema_of::<DoctorReport>()),
        ("error", schema_of::<ErrorDocument>()),
        ("explanation", schema_of::<ErrorExplanation>()),
        ("features", schema_of::<FeatureSummary>()),
        ("generation", schema_of::<GenerationResult>()),
        ("init", schema_of::<InitResult>()),
        ("tools", schema_of::<ToolExport>()),
        ("validation", schema_of::<ValidationResult>()),
    ]
}

/// Schema of `spikard.toml`, published next to the others as `spikard-toml`.
#[must_use]
pub fn project_file() -> Schema {
    SchemaSettings::draft2020_12()
        .into_generator()
        .into_root_schema_for::<ProjectConfig>()
}

fn schema_of<T: JsonSchema>() -> Schema {
    SchemaSettings::draft2020_12()
        .for_serialize()
        .into_generator()
        .into_root_schema_for::<T>()
}
