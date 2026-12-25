//! The operations of the CLI and the MCP server.
//!
//! Every operation is a function with one request type and one result type. The request types derive
//! the command line arguments and the JSON schema of the MCP tool, so the two front ends accept the
//! same options with the same names, values and defaults. The adapters in [`crate::cli`] and
//! `crate::mcp` parse a request, call the function and format the result.

mod generate;
mod options;
mod project;

pub use generate::{
    GenerateAsyncapiBundleRequest, GenerateAsyncapiFixturesRequest, GenerateAsyncapiHandlersRequest,
    GenerateAsyncapiTestAppRequest, GenerateGraphqlRequest, GenerateJsonrpcRequest, GenerateOpenapiRequest,
    GeneratePhpDtoRequest, GenerateProtobufRequest, GenerateSqlRequest, generate_asyncapi_bundle,
    generate_asyncapi_fixtures, generate_asyncapi_handlers, generate_asyncapi_test_app, generate_graphql,
    generate_jsonrpc, generate_openapi, generate_php_dto, generate_protobuf, generate_sql,
};
pub use options::{DecimalMode, DtoStyle, GraphqlTarget, Language, ProtobufTarget, SqlDialect, Transport};
pub use project::{
    AsyncApiValidationSummary, FeatureSummary, FeaturesRequest, GeneratedOutput, InitProjectRequest, InputSupport,
    LanguageSupport, SpecInput, ValidateAsyncapiRequest, doctor, features, init_project, validate_asyncapi,
};

pub use crate::codegen::CodegenOutcome;
pub use crate::doctor::{DoctorReport, DoctorRequest};
pub use crate::init::InitResponse;

use crate::doctor::DoctorError;
use thiserror::Error;

/// Names of one operation in the two front ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Operation {
    /// Subcommands of the `spikard` binary, separated by spaces
    pub command: &'static str,
    /// Tool of the MCP server
    pub tool: &'static str,
}

impl Operation {
    const fn new(command: &'static str, tool: &'static str) -> Self {
        Self { command, tool }
    }
}

/// Every operation. A CLI command exists if and only if the MCP tool does.
pub const OPERATIONS: [Operation; 14] = [
    Operation::new("init", "init_project"),
    Operation::new("generate openapi", "generate_openapi"),
    Operation::new("generate asyncapi", "generate_asyncapi_handlers"),
    Operation::new("generate jsonrpc", "generate_jsonrpc"),
    Operation::new("generate graphql", "generate_graphql"),
    Operation::new("generate protobuf", "generate_protobuf"),
    Operation::new("generate php-dto", "generate_php_dto"),
    Operation::new("generate sql", "generate_sql"),
    Operation::new("testing asyncapi fixtures", "generate_asyncapi_fixtures"),
    Operation::new("testing asyncapi test-app", "generate_asyncapi_test_app"),
    Operation::new("testing asyncapi all", "generate_asyncapi_bundle"),
    Operation::new("validate-asyncapi", "validate_asyncapi"),
    Operation::new("doctor", "doctor"),
    Operation::new("features", "get_features"),
];

/// Why an operation failed.
#[derive(Debug, Error)]
pub enum OperationError {
    /// The DTO style belongs to another language
    #[error("DTO '{dto}' is not supported for {language}")]
    UnsupportedDto { dto: DtoStyle, language: Language },

    /// RBS signatures were requested for a language other than Ruby
    #[error("GraphQL target 'rbs' exists for Ruby only, not for {language}")]
    RbsWithoutRuby { language: Language },

    /// A list that needs a value is empty
    #[error("at least one `{option}` is required")]
    MissingValue { option: &'static str },

    /// The doctor could not inspect the project
    #[error(transparent)]
    Doctor(#[from] DoctorError),

    /// The operation started and failed
    #[error(transparent)]
    Failed(#[from] anyhow::Error),
}

impl OperationError {
    /// Whether the request itself is wrong, as opposed to its execution.
    #[must_use]
    pub const fn is_invalid_request(&self) -> bool {
        match self {
            Self::UnsupportedDto { .. } | Self::RbsWithoutRuby { .. } | Self::MissingValue { .. } | Self::Doctor(_) => {
                true
            }
            Self::Failed(_) => false,
        }
    }
}
