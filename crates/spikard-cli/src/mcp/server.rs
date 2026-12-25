//! MCP adapter of the operations: every tool parses a request, runs one operation and returns its result.

use super::errors::to_mcp_error;
use crate::operations::{
    self, AsyncApiValidationSummary, CodegenOutcome, DoctorReport, DoctorRequest, FeatureSummary, FeaturesRequest,
    GenerateAsyncapiBundleRequest, GenerateAsyncapiFixturesRequest, GenerateAsyncapiHandlersRequest,
    GenerateAsyncapiTestAppRequest, GenerateGraphqlRequest, GenerateJsonrpcRequest, GenerateOpenapiRequest,
    GeneratePhpDtoRequest, GenerateProtobufRequest, GenerateSqlRequest, InitProjectRequest, InitResponse,
    OperationError, ValidateAsyncapiRequest,
};
use rmcp::{
    ServerHandler, ServiceExt,
    handler::server::{
        router::tool::ToolRouter,
        wrapper::{Json, Parameters},
    },
    model::*,
    tool, tool_handler, tool_router,
    transport::stdio,
};

#[cfg(feature = "mcp-http")]
use rmcp::transport::streamable_http_server::{StreamableHttpService, session::local::LocalSessionManager};

/// MCP server for Spikard's codegen-first workflows.
#[derive(Clone)]
pub struct SpikardMcp {
    // reason: tool_router is read by #[tool_router] macro-generated ServerHandler impl;
    #[allow(dead_code)]
    tool_router: ToolRouter<SpikardMcp>,
}

impl SpikardMcp {
    /// Create a new MCP server instance.
    #[must_use]
    pub fn new() -> Self {
        Self {
            tool_router: Self::tool_router(),
        }
    }
}

#[tool_router]
impl SpikardMcp {
    /// Initialize a new Spikard project scaffold.
    #[tool(
        description = "Initialize a new Spikard project in the requested language and return the created files and next steps.",
        annotations(
            title = "Init Project",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn init_project(
        &self,
        Parameters(request): Parameters<InitProjectRequest>,
    ) -> Result<Json<InitResponse>, ErrorData> {
        run_blocking(move || operations::init_project(request)).await
    }

    /// Generate OpenAPI server handlers.
    #[tool(
        description = "Generate Spikard server handlers from an OpenAPI schema.",
        annotations(
            title = "Generate OpenAPI",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_openapi(
        &self,
        Parameters(request): Parameters<GenerateOpenapiRequest>,
    ) -> Result<Json<CodegenOutcome>, ErrorData> {
        run_blocking(move || operations::generate_openapi(request)).await
    }

    /// Generate AsyncAPI handler scaffolding.
    #[tool(
        description = "Generate AsyncAPI handler scaffolding for a target language.",
        annotations(
            title = "Generate AsyncAPI Handlers",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_asyncapi_handlers(
        &self,
        Parameters(request): Parameters<GenerateAsyncapiHandlersRequest>,
    ) -> Result<Json<CodegenOutcome>, ErrorData> {
        run_blocking(move || operations::generate_asyncapi_handlers(request)).await
    }

    /// Generate JSON-RPC handlers from an OpenRPC schema.
    #[tool(
        description = "Generate JSON-RPC handlers from an OpenRPC schema.",
        annotations(
            title = "Generate JSON-RPC",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_jsonrpc(
        &self,
        Parameters(request): Parameters<GenerateJsonrpcRequest>,
    ) -> Result<Json<CodegenOutcome>, ErrorData> {
        run_blocking(move || operations::generate_jsonrpc(request)).await
    }

    /// Generate GraphQL code.
    #[tool(
        description = "Generate GraphQL types, resolvers, or schema definitions for a target language.",
        annotations(
            title = "Generate GraphQL",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_graphql(
        &self,
        Parameters(request): Parameters<GenerateGraphqlRequest>,
    ) -> Result<Json<CodegenOutcome>, ErrorData> {
        run_blocking(move || operations::generate_graphql(request)).await
    }

    /// Generate Protobuf code.
    #[tool(
        description = "Generate Protobuf messages and gRPC services for a target language.",
        annotations(
            title = "Generate Protobuf",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_protobuf(
        &self,
        Parameters(request): Parameters<GenerateProtobufRequest>,
    ) -> Result<Json<CodegenOutcome>, ErrorData> {
        run_blocking(move || operations::generate_protobuf(request)).await
    }

    /// Generate PHP DTO helper classes.
    #[tool(
        description = "Generate the PHP DTO classes used for Spikard integrations.",
        annotations(
            title = "Generate PHP DTO",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_php_dto(
        &self,
        Parameters(request): Parameters<GeneratePhpDtoRequest>,
    ) -> Result<Json<CodegenOutcome>, ErrorData> {
        run_blocking(move || operations::generate_php_dto(&request)).await
    }

    /// Generate routes, an OpenAPI spec, and a language sidecar from annotated SQL.
    #[tool(
        description = "Generate routes, an OpenAPI 3.1 spec, and a language sidecar from annotated SQL queries (via scythe).",
        annotations(
            title = "Generate SQL Handlers",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_sql(
        &self,
        Parameters(request): Parameters<GenerateSqlRequest>,
    ) -> Result<Json<CodegenOutcome>, ErrorData> {
        run_blocking(move || operations::generate_sql(request)).await
    }

    /// Generate AsyncAPI fixtures.
    #[tool(
        description = "Generate AsyncAPI test fixtures used by Spikard's codegen-first testing flows.",
        annotations(
            title = "Generate AsyncAPI Fixtures",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_asyncapi_fixtures(
        &self,
        Parameters(request): Parameters<GenerateAsyncapiFixturesRequest>,
    ) -> Result<Json<CodegenOutcome>, ErrorData> {
        run_blocking(move || operations::generate_asyncapi_fixtures(request)).await
    }

    /// Generate an AsyncAPI test application.
    #[tool(
        description = "Generate a language-specific AsyncAPI test application.",
        annotations(
            title = "Generate AsyncAPI Test App",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_asyncapi_test_app(
        &self,
        Parameters(request): Parameters<GenerateAsyncapiTestAppRequest>,
    ) -> Result<Json<CodegenOutcome>, ErrorData> {
        run_blocking(move || operations::generate_asyncapi_test_app(request)).await
    }

    /// Generate the full AsyncAPI fixture and app bundle.
    #[tool(
        description = "Generate AsyncAPI fixtures and test apps for all supported languages.",
        annotations(
            title = "Generate AsyncAPI Bundle",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_asyncapi_bundle(
        &self,
        Parameters(request): Parameters<GenerateAsyncapiBundleRequest>,
    ) -> Result<Json<CodegenOutcome>, ErrorData> {
        run_blocking(move || operations::generate_asyncapi_bundle(request)).await
    }

    /// Validate an AsyncAPI schema and return the summary.
    #[tool(
        description = "Validate an AsyncAPI schema and return its protocol and channel summary.",
        annotations(
            title = "Validate AsyncAPI",
            read_only_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn validate_asyncapi(
        &self,
        Parameters(request): Parameters<ValidateAsyncapiRequest>,
    ) -> Result<Json<AsyncApiValidationSummary>, ErrorData> {
        run_blocking(move || operations::validate_asyncapi(&request)).await
    }

    /// Find the language tools of a project and run its checks.
    #[tool(
        description = "Find the language tools of a project, run its type checks, linters and builds, and report which tools are missing and which checks failed.",
        annotations(
            title = "Doctor",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = true
        )
    )]
    async fn doctor(&self, Parameters(request): Parameters<DoctorRequest>) -> Result<Json<DoctorReport>, ErrorData> {
        run_blocking(move || operations::doctor(&request)).await
    }

    /// Return the current feature summary.
    #[tool(
        description = "Return the languages, packages, support tiers and generators of this Spikard version.",
        annotations(
            title = "Get Features",
            read_only_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_features(
        &self,
        Parameters(request): Parameters<FeaturesRequest>,
    ) -> Result<Json<FeatureSummary>, ErrorData> {
        Ok(Json(operations::features(&request)))
    }
}

#[tool_handler]
impl ServerHandler for SpikardMcp {
    fn get_info(&self) -> ServerInfo {
        let mut capabilities = ServerCapabilities::default();
        capabilities.tools = Some(ToolsCapability::default());

        let server_info = Implementation::new("spikard-mcp", env!("CARGO_PKG_VERSION"))
            .with_title("Spikard MCP Server")
            .with_description(
                "Codegen-first MCP server for project scaffolding, schema validation, and test-app generation.",
            )
            .with_website_url("https://goldziher.github.io/spikard/");

        InitializeResult::new(capabilities)
            .with_server_info(server_info)
            .with_instructions(
                "Use these tools to scaffold new Spikard projects, generate code from API schemas, validate AsyncAPI documents, and create fixture-driven test assets.",
            )
    }
}

impl Default for SpikardMcp {
    fn default() -> Self {
        Self::new()
    }
}

/// Start the MCP server over stdio.
///
/// # Errors
///
/// Returns an error if the transport cannot start or fails while serving.
pub async fn start_mcp_server() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let service = SpikardMcp::new().serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}

/// Start the MCP server over HTTP stream transport.
///
/// # Errors
///
/// Returns an error if the transport cannot start or fails while serving.
#[cfg(feature = "mcp-http")]
pub async fn start_mcp_server_http(
    host: impl AsRef<str>,
    port: u16,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    use axum::Router;
    use std::net::SocketAddr;

    let http_service = StreamableHttpService::new(
        || Ok(SpikardMcp::new()),
        LocalSessionManager::default().into(),
        Default::default(),
    );
    let router = Router::new().nest_service("/mcp", http_service);

    let addr: SocketAddr = format!("{}:{}", host.as_ref(), port)
        .parse()
        .map_err(|e| format!("Invalid address: {}", e))?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, router).await?;
    Ok(())
}

/// Run an operation off the async runtime via `spawn_blocking` and wrap the result in [`Json`] so
/// rmcp emits both `structured_content` and an advertised `outputSchema` (SEP-2106) for the tool.
async fn run_blocking<T, F>(operation: F) -> Result<Json<T>, ErrorData>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, OperationError> + Send + 'static,
{
    tokio::task::spawn_blocking(operation)
        .await
        .map_err(|error| ErrorData::internal_error(format!("the operation did not finish: {error}"), None))?
        .map(Json)
        .map_err(to_mcp_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_tool_is_an_operation() {
        let tools = SpikardMcp::tool_router().list_all();
        let names: BTreeSet<&str> = tools.iter().map(|tool| tool.name.as_ref()).collect();
        let operations: BTreeSet<&str> = operations::OPERATIONS.iter().map(|operation| operation.tool).collect();

        assert_eq!(names, operations);
        assert_eq!(tools.len(), operations::OPERATIONS.len());
    }

    #[test]
    fn test_server_info() {
        let info = SpikardMcp::new().get_info();

        assert_eq!(info.server_info.name, "spikard-mcp");
        assert_eq!(info.server_info.version, env!("CARGO_PKG_VERSION"));
        assert!(info.capabilities.tools.is_some());
    }

    #[test]
    fn input_schemas_list_the_closed_sets_and_reject_other_fields() {
        let tools = SpikardMcp::tool_router().list_all();
        let openapi = tools
            .iter()
            .find(|tool| tool.name == "generate_openapi")
            .expect("generate_openapi tool");
        let schema = serde_json::Value::Object(openapi.input_schema.as_ref().clone());

        assert_eq!(schema["additionalProperties"], false);
        assert_eq!(schema["required"], serde_json::json!(["schema"]));
        let text = schema.to_string();
        assert!(
            text.contains(r#"["dataclass","msgspec","zod","dry-schema","serde","readonly-class"]"#),
            "{text}"
        );
        assert!(
            text.contains(r#"["python","typescript","rust","ruby","php","elixir"]"#),
            "{text}"
        );
    }

    #[tokio::test]
    async fn an_invalid_request_is_reported_as_invalid_params() {
        let request = serde_json::from_value(serde_json::json!({ "schema": "missing.yaml", "dto": "zod" }))
            .expect("request parses");
        let error = SpikardMcp::new()
            .generate_openapi(Parameters(request))
            .await
            .err()
            .expect("zod is not a Python style");
        assert_eq!(error.code, ErrorCode::INVALID_PARAMS);
    }
}
