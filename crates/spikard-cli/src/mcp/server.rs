//! MCP adapter of the operations: every tool parses a request, runs one operation and returns its result.

use super::contract::{Parameters, ToolError, output_schema};
use super::roots;
use crate::operations::{
    self, DoctorReport, DoctorRequest, FeatureSummary, FeaturesRequest, GenerateAsyncapiBundleRequest,
    GenerateAsyncapiFixturesRequest, GenerateAsyncapiHandlersRequest, GenerateAsyncapiTestAppRequest,
    GenerateGraphqlRequest, GenerateJsonrpcRequest, GenerateOpenapiRequest, GeneratePhpDtoRequest,
    GenerateProjectRequest, GenerateProtobufRequest, GenerateSqlRequest, GenerationResult, InitProjectRequest,
    InitResult, OperationError, ValidateRequest, ValidationResult,
};
use rmcp::{
    RoleServer, ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Json},
    model::{ErrorData, Implementation, InitializeResult, ServerCapabilities, ServerConfig, ToolsCapability},
    service::NotificationContext,
    tool, tool_handler, tool_router,
    transport::stdio,
};

use crate::workspace::{Workspace, WorkspaceError};
use std::sync::Arc;
use tokio::sync::{Notify, watch};

/// Tools that change the disk although their annotation says they are not destructive, with the reason.
#[cfg(test)]
const NOT_DESTRUCTIVE: [(&str, &str); 1] = [(
    "doctor",
    "it runs the checks of the project, which write build caches and do not replace source files",
)];

/// Why the MCP server could not start or stopped.
#[derive(Debug, thiserror::Error)]
pub enum McpServerError {
    /// Neither the caller nor the client names a project root
    #[error(transparent)]
    Workspace(#[from] WorkspaceError),

    /// The transport failed
    #[error(transparent)]
    Transport(Box<dyn std::error::Error + Send + Sync>),
}

impl McpServerError {
    pub(super) fn transport(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> Self {
        Self::Transport(error.into())
    }
}

/// MCP server for Spikard's codegen-first workflows.
///
/// Every path of a tool call is resolved below one project root. The caller sets it, or the client does
/// after the handshake. Until then, tool calls that need it wait.
#[derive(Clone)]
pub struct SpikardMcp {
    tool_router: ToolRouter<Self>,
    workspace: watch::Receiver<Option<Arc<Workspace>>>,
    initialized: Arc<Notify>,
}

impl SpikardMcp {
    /// Create a server for the project in `workspace`.
    #[must_use]
    pub fn new(workspace: Workspace) -> Self {
        Self::reading(watch::channel(Some(Arc::new(workspace))).1)
    }

    fn reading(workspace: watch::Receiver<Option<Arc<Workspace>>>) -> Self {
        Self {
            tool_router: Self::tool_router(),
            workspace,
            initialized: Arc::new(Notify::new()),
        }
    }

    /// Run an operation off the async runtime and wrap the result in [`Json`], so that rmcp emits it as
    /// structured content.
    async fn run<T, F>(&self, operation: F) -> Result<Json<T>, ToolError>
    where
        T: Send + 'static,
        F: FnOnce(&Workspace) -> Result<T, OperationError> + Send + 'static,
    {
        let workspace = self
            .workspace
            .clone()
            .wait_for(Option::is_some)
            .await
            .ok()
            .and_then(|workspace| workspace.clone())
            .ok_or_else(|| server_fault("the server stopped before it had a project root"))?;
        tokio::task::spawn_blocking(move || operation(&workspace))
            .await
            .map_err(|error| {
                tracing::error!(%error, "an operation did not finish");
                server_fault("the operation did not finish")
            })?
            .map(Json)
            .map_err(|error| ToolError::from(&error))
    }
}

fn server_fault(message: &'static str) -> ToolError {
    ToolError::Protocol(ErrorData::internal_error(message, None))
}

#[tool_router]
impl SpikardMcp {
    /// Initialize a new Spikard project scaffold.
    #[tool(
        description = "Initialize a new Spikard project in the requested language and return the created files and next steps.",
        output_schema = output_schema::<InitResult>(),
        annotations(
            title = "Init Project",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn init_project(
        &self,
        Parameters(request): Parameters<InitProjectRequest>,
    ) -> Result<Json<InitResult>, ToolError> {
        self.run(move |workspace| operations::init_project(workspace, &request))
            .await
    }

    /// Generate everything that the project file lists.
    #[tool(
        description = "Generate everything that the spikard.toml of the project lists. Prefer this to the other generate tools if the project has a spikard.toml with targets.",
        output_schema = output_schema::<GenerationResult>(),
        annotations(
            title = "Generate Project",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_project(
        &self,
        Parameters(request): Parameters<GenerateProjectRequest>,
    ) -> Result<Json<GenerationResult>, ToolError> {
        self.run(move |workspace| operations::generate_project(workspace, &request))
            .await
    }

    /// Generate `OpenAPI` server handlers.
    #[tool(
        description = "Generate Spikard server handlers from an OpenAPI schema.",
        output_schema = output_schema::<GenerationResult>(),
        annotations(
            title = "Generate OpenAPI",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_openapi(
        &self,
        Parameters(request): Parameters<GenerateOpenapiRequest>,
    ) -> Result<Json<GenerationResult>, ToolError> {
        self.run(move |workspace| operations::generate_openapi(workspace, &request))
            .await
    }

    /// Generate `AsyncAPI` handler scaffolding.
    #[tool(
        description = "Generate AsyncAPI handler scaffolding for a target language.",
        output_schema = output_schema::<GenerationResult>(),
        annotations(
            title = "Generate AsyncAPI Handlers",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_asyncapi_handlers(
        &self,
        Parameters(request): Parameters<GenerateAsyncapiHandlersRequest>,
    ) -> Result<Json<GenerationResult>, ToolError> {
        self.run(move |workspace| operations::generate_asyncapi_handlers(workspace, &request))
            .await
    }

    /// Generate JSON-RPC handlers from an `OpenRPC` schema.
    #[tool(
        description = "Generate JSON-RPC handlers from an OpenRPC schema.",
        output_schema = output_schema::<GenerationResult>(),
        annotations(
            title = "Generate JSON-RPC",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_jsonrpc(
        &self,
        Parameters(request): Parameters<GenerateJsonrpcRequest>,
    ) -> Result<Json<GenerationResult>, ToolError> {
        self.run(move |workspace| operations::generate_jsonrpc(workspace, &request))
            .await
    }

    /// Generate GraphQL code.
    #[tool(
        description = "Generate GraphQL types, resolvers, or schema definitions for a target language.",
        output_schema = output_schema::<GenerationResult>(),
        annotations(
            title = "Generate GraphQL",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_graphql(
        &self,
        Parameters(request): Parameters<GenerateGraphqlRequest>,
    ) -> Result<Json<GenerationResult>, ToolError> {
        self.run(move |workspace| operations::generate_graphql(workspace, &request))
            .await
    }

    /// Generate Protobuf code.
    #[tool(
        description = "Generate Protobuf messages and gRPC services for a target language.",
        output_schema = output_schema::<GenerationResult>(),
        annotations(
            title = "Generate Protobuf",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_protobuf(
        &self,
        Parameters(request): Parameters<GenerateProtobufRequest>,
    ) -> Result<Json<GenerationResult>, ToolError> {
        self.run(move |workspace| operations::generate_protobuf(workspace, &request))
            .await
    }

    /// Generate PHP DTO helper classes.
    #[tool(
        description = "Generate the PHP DTO classes used for Spikard integrations.",
        output_schema = output_schema::<GenerationResult>(),
        annotations(
            title = "Generate PHP DTO",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_php_dto(
        &self,
        Parameters(request): Parameters<GeneratePhpDtoRequest>,
    ) -> Result<Json<GenerationResult>, ToolError> {
        self.run(move |workspace| operations::generate_php_dto(workspace, &request))
            .await
    }

    /// Generate routes, an `OpenAPI` spec, and a language sidecar from annotated SQL.
    #[tool(
        description = "Generate routes, an OpenAPI 3.1 spec, and a language sidecar from annotated SQL queries (via scythe).",
        output_schema = output_schema::<GenerationResult>(),
        annotations(
            title = "Generate SQL Handlers",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_sql(
        &self,
        Parameters(request): Parameters<GenerateSqlRequest>,
    ) -> Result<Json<GenerationResult>, ToolError> {
        self.run(move |workspace| operations::generate_sql(workspace, &request))
            .await
    }

    /// Generate `AsyncAPI` fixtures.
    #[tool(
        description = "Generate AsyncAPI test fixtures used by Spikard's codegen-first testing flows.",
        output_schema = output_schema::<GenerationResult>(),
        annotations(
            title = "Generate AsyncAPI Fixtures",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_asyncapi_fixtures(
        &self,
        Parameters(request): Parameters<GenerateAsyncapiFixturesRequest>,
    ) -> Result<Json<GenerationResult>, ToolError> {
        self.run(move |workspace| operations::generate_asyncapi_fixtures(workspace, &request))
            .await
    }

    /// Generate an `AsyncAPI` test application.
    #[tool(
        description = "Generate a language-specific AsyncAPI test application.",
        output_schema = output_schema::<GenerationResult>(),
        annotations(
            title = "Generate AsyncAPI Test App",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_asyncapi_test_app(
        &self,
        Parameters(request): Parameters<GenerateAsyncapiTestAppRequest>,
    ) -> Result<Json<GenerationResult>, ToolError> {
        self.run(move |workspace| operations::generate_asyncapi_test_app(workspace, &request))
            .await
    }

    /// Generate the full `AsyncAPI` fixture and app bundle.
    #[tool(
        description = "Generate AsyncAPI fixtures and test apps for all supported languages.",
        output_schema = output_schema::<GenerationResult>(),
        annotations(
            title = "Generate AsyncAPI Bundle",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn generate_asyncapi_bundle(
        &self,
        Parameters(request): Parameters<GenerateAsyncapiBundleRequest>,
    ) -> Result<Json<GenerationResult>, ToolError> {
        self.run(move |workspace| operations::generate_asyncapi_bundle(workspace, &request))
            .await
    }

    /// Check whether code can be generated from a schema.
    #[tool(
        description = "Check whether code can be generated from an OpenAPI, AsyncAPI, OpenRPC, GraphQL, Protobuf or SQL schema. Returns `valid` and diagnostics with their locations, and writes nothing.",
        output_schema = output_schema::<ValidationResult>(),
        annotations(
            title = "Validate",
            read_only_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn validate(
        &self,
        Parameters(request): Parameters<ValidateRequest>,
    ) -> Result<Json<ValidationResult>, ToolError> {
        self.run(move |workspace| operations::validate(workspace, &request))
            .await
    }

    /// Find the language tools of a project and run its checks.
    #[tool(
        description = "Find the language tools of a project, run its type checks, linters and builds, and report which tools are missing and which checks failed.",
        output_schema = output_schema::<DoctorReport>(),
        annotations(
            title = "Doctor",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = true
        )
    )]
    async fn doctor(&self, Parameters(request): Parameters<DoctorRequest>) -> Result<Json<DoctorReport>, ToolError> {
        self.run(move |workspace| operations::doctor(workspace, &request)).await
    }

    /// Return the current feature summary.
    #[tool(
        description = "Return the languages, packages, support tiers and generators of this Spikard version.",
        output_schema = output_schema::<FeatureSummary>(),
        annotations(
            title = "Get Features",
            read_only_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    #[allow(clippy::unused_self, reason = "the tool router calls every tool as a method")]
    async fn get_features(
        &self,
        Parameters(request): Parameters<FeaturesRequest>,
    ) -> Result<Json<FeatureSummary>, ToolError> {
        Ok(Json(operations::features(&request)))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for SpikardMcp {
    async fn on_initialized(&self, _context: NotificationContext<RoleServer>) {
        tracing::info!("client initialized");
        self.initialized.notify_one();
    }

    fn get_info(&self) -> ServerConfig {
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
                "Use these tools to scaffold new Spikard projects, generate code from API schemas, validate schemas of every kind, and create fixture-driven test assets.",
            )
    }
}

/// Start the MCP server over stdio.
///
/// Without a workspace the client has to name the project root, as an MCP root.
///
/// # Errors
///
/// Returns an error if there is no project root, or if the transport cannot start or fails while serving.
#[allow(clippy::significant_drop_tightening, reason = "`waiting` consumes the service")]
pub async fn start_mcp_server(workspace: Option<Workspace>) -> Result<(), McpServerError> {
    let (sender, receiver) = watch::channel(workspace.map(Arc::new));
    let server = SpikardMcp::reading(receiver);
    let initialized = Arc::clone(&server.initialized);
    let service = server.serve(stdio()).await.map_err(McpServerError::transport)?;

    if sender.borrow().is_none() {
        let workspace = roots::workspace_of_client(service.peer(), &initialized).await?;
        tracing::info!(root = %workspace.root().display(), "using the project root of the client");
        sender.send_replace(Some(Arc::new(workspace)));
    }
    service.waiting().await.map_err(McpServerError::transport)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rmcp::model::{ErrorCode, Tool};
    use std::collections::BTreeSet;
    use std::path::Path;

    fn server() -> SpikardMcp {
        SpikardMcp::new(Workspace::at(Path::new(env!("CARGO_MANIFEST_DIR"))).expect("root"))
    }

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
        let info = server().get_info();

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
        let request =
            serde_json::from_value(serde_json::json!({ "schema": "missing.yaml", "language": "python", "dto": "zod" }))
                .expect("request parses");
        let error = server()
            .generate_openapi(Parameters(request))
            .await
            .err()
            .expect("zod is not a Python style");
        assert!(
            matches!(&error, ToolError::Protocol(error) if error.code == ErrorCode::INVALID_PARAMS),
            "{error:?}"
        );
    }

    #[tokio::test]
    async fn a_refused_path_carries_the_structured_error() {
        let request =
            serde_json::from_value(serde_json::json!({ "schema": "../../../api.yaml", "language": "python" }))
                .expect("request");
        let error = server()
            .generate_openapi(Parameters(request))
            .await
            .err()
            .expect("the path leaves the root");
        assert!(
            matches!(&error, ToolError::Operation(document) if document["error"]["code"] == "path_outside_root"),
            "{error:?}"
        );
    }

    fn has_option(tool: &Tool, option: &str) -> bool {
        tool.input_schema
            .get("properties")
            .is_some_and(|properties| properties.get(option).is_some())
    }

    #[test]
    fn annotations_say_what_the_tools_do() {
        for tool in SpikardMcp::tool_router().list_all() {
            let name = tool.name.as_ref();
            let annotations = tool.annotations.as_ref().expect("every tool has annotations");
            let writes = has_option(&tool, "force");
            let exempt = NOT_DESTRUCTIVE.iter().any(|(exempt, _)| *exempt == name);

            assert!(!(writes && exempt), "{name} can overwrite files");
            assert_eq!(annotations.read_only_hint, Some(!writes && !exempt), "{name}");
            if annotations.read_only_hint == Some(false) {
                assert_eq!(annotations.destructive_hint, Some(writes), "{name}");
            }
        }
    }

    #[test]
    fn every_tool_that_writes_has_a_dry_run() {
        let tools = SpikardMcp::tool_router().list_all();
        let with = |option: &str| -> BTreeSet<String> {
            tools
                .iter()
                .filter(|tool| has_option(tool, option))
                .map(|tool| tool.name.to_string())
                .collect()
        };
        assert_eq!(with("dry_run"), with("force"));
        assert_eq!(with("dry_run").len(), 12);
    }
}
