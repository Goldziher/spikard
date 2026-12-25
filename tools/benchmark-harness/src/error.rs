use std::net::SocketAddr;
use std::path::PathBuf;

use crate::apps::Language;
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

    #[error("{}: {source}", .path.display())]
    ResultFile { path: PathBuf, source: Box<Self> },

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

    #[error("cannot measure memory and CPU time: {0}")]
    Cgroup(String),

    #[error("the {language} app failed: {message}")]
    App { language: Language, message: String },

    #[error("{tool} failed: {message}")]
    Tool { tool: String, message: String },

    #[error("the apps do not answer as expected, no load was generated:\n{}", .0.join("\n"))]
    AppsRejected(Vec<String>),

    #[error("not supported: {0}")]
    NotSupported(&'static str),

    #[error("the apps did not answer every request of the load as expected:\n{}", .0.join("\n"))]
    LoadFailed(Vec<String>),

    #[error("fewer than five valid runs:\n{}", .0.join("\n"))]
    Incomplete(Vec<String>),

    #[error("there is no workload '{0}'")]
    UnknownWorkload(String),

    #[error("cannot measure the noise floor: {0}")]
    NoiseFloor(&'static str),
}
