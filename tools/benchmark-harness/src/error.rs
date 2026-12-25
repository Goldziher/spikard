use std::net::SocketAddr;
use std::path::PathBuf;

use crate::results::SCHEMA_VERSION;
use crate::template::TemplateError;

/// Why a workload could not be run or its result not recorded.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cannot access {}: {source}", .path.display())]
    File { path: PathBuf, source: std::io::Error },

    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),

    #[error("the JSON Schema of {document} is invalid: {message}")]
    Schema { document: String, message: String },

    #[error("{document} is invalid: {}", .problems.join("; "))]
    InvalidDocument { document: String, problems: Vec<String> },

    #[error("unknown result schema_version {found}, this harness reads version {supported}", supported = SCHEMA_VERSION)]
    UnknownSchemaVersion { found: String },

    #[error(transparent)]
    Template(#[from] TemplateError),

    #[error("workload '{workload}' cannot build its request: {message}")]
    Request { workload: String, message: String },

    #[error("no response from {address}: {message}")]
    Connection { address: SocketAddr, message: String },

    #[error("workload '{workload}' failed its response assertion, no load was generated: {}", .problems.join("; "))]
    AssertionFailed { workload: String, problems: Vec<String> },

    #[error("cannot describe this host: {0}")]
    Host(String),

    #[error("cannot measure the noise floor: {0}")]
    NoiseFloor(&'static str),
}
