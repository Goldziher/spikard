//! The operations of the CLI and the MCP server.
//!
//! Every operation is a function with one request type and one result type. The request types derive
//! the command line arguments and the JSON schema of the MCP tool, so the two front ends accept the
//! same options with the same names, values and defaults. The adapters in [`crate::cli`] and
//! `crate::mcp` parse a request, call the function and format the result.
//!
//! An operation that touches files takes the [`Workspace`](crate::workspace::Workspace) that its paths
//! have to stay in. One that writes files first plans the write: a dry run returns the plan, and a
//! conflict stops the run before the first write.

mod diff;
mod error;
mod explain;
mod generate;
mod locate;
mod options;
mod plan;
mod project;
mod project_file;
pub(crate) mod repository;
#[cfg(feature = "mcp")]
pub mod schemas;
mod spec;
mod tools;
mod validate;

pub(crate) use error::INTERNAL_ERROR_HINT;
pub use error::{ErrorCode, ErrorDocument, ErrorLocation, ErrorReport, ExitStatus, OperationError, sources};
pub use explain::{ErrorExplanation, ExplainErrorRequest, explain_error};
pub use generate::{
    GenerateAsyncapiHandlersRequest, GenerateGraphqlRequest, GenerateJsonrpcRequest, GenerateOpenapiRequest,
    GenerateOptions, GenerateProjectRequest, GenerateProtobufRequest, GenerateSqlRequest, generate_asyncapi_handlers,
    generate_graphql, generate_jsonrpc, generate_openapi, generate_project, generate_protobuf, generate_sql,
};
pub use locate::SpecLocation;
pub use options::{DecimalMode, DtoStyle, GraphqlTarget, Language, ProtobufTarget, SpecInput, SqlDialect, Transport};
pub use plan::{FileAction, FileReport, GenerationResult};
pub use project::{
    AsyncApiValidationSummary, FeatureSummary, FeaturesRequest, GeneratedOutput, InitProjectRequest, InitResult,
    InputSupport, LanguageSupport, ValidateAsyncapiRequest, doctor, features, init_project, validate_asyncapi,
};
pub use tools::{ExportToolsRequest, ToolExport, export_tools};
pub use validate::{Severity, SpecDiagnostic, ValidateRequest, ValidationResult, validate};

pub use crate::doctor::{DoctorReport, DoctorRequest};

/// Names of one operation in the two front ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Operation {
    /// Subcommands of the `spikard` binary, separated by spaces
    pub command: &'static str,
    /// Tool of the MCP server
    pub tool: &'static str,
    /// Published JSON schema of the result, a name in `schemas::published`
    pub schema: &'static str,
}

impl Operation {
    const fn new(command: &'static str, tool: &'static str, schema: &'static str) -> Self {
        Self { command, tool, schema }
    }
}

/// Every operation. A CLI command exists if and only if the MCP tool does, except for hidden aliases.
pub const OPERATIONS: [Operation; 13] = [
    Operation::new("init", "init_project", "init"),
    Operation::new("generate", "generate_project", "generation"),
    Operation::new("generate openapi", "generate_openapi", "generation"),
    Operation::new("generate asyncapi", "generate_asyncapi_handlers", "generation"),
    Operation::new("generate jsonrpc", "generate_jsonrpc", "generation"),
    Operation::new("generate graphql", "generate_graphql", "generation"),
    Operation::new("generate protobuf", "generate_protobuf", "generation"),
    Operation::new("generate sql", "generate_sql", "generation"),
    Operation::new("validate", "validate", "validation"),
    Operation::new("tools export", "export_tools", "tools"),
    Operation::new("doctor", "doctor", "doctor"),
    Operation::new("explain", "explain_error", "explanation"),
    Operation::new("features", "get_features", "features"),
];
