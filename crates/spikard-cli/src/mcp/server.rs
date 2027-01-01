//! MCP adapter of the operations: every tool parses a request, runs one operation and returns its result.

use super::contract::{Parameters, ToolError, output_schema};
use super::roots::{self, ClientRoot};
use crate::operations::{
    self, DoctorReport, DoctorRequest, ErrorExplanation, ExplainErrorRequest, ExportToolsRequest, FeatureSummary, FeaturesRequest,
    GenerateAsyncapiHandlersRequest, GenerateGraphqlRequest, GenerateJsonrpcRequest, GenerateOpenapiRequest,
    GenerateProjectRequest, GenerateProtobufRequest, GenerateSqlRequest, GenerationResult, InitProjectRequest,
    InitResult, OperationError, ToolExport, ValidateRequest, ValidationResult,
};
use rmcp::{
    RoleServer, ServerHandler, ServiceExt,
    handler::server::{
        router::tool::ToolRouter,
        tool::{IntoCallToolResult, ToolCallContext},
        wrapper::Json,
    },
    model::{
        CallToolRequestParams, CallToolResponse, ErrorData, Implementation, InitializeResult, ProtocolVersion,
        ServerCapabilities, ServerConfig, ToolsCapability,
    },
    service::RequestContext,
    tool, tool_handler, tool_router,
    transport::stdio,
};

use crate::workspace::Workspace;
use std::borrow::Cow;
use std::sync::Arc;

/// The only revision that the server answers: `spikard_http::mcp::PROTOCOL_REVISION`, which a test holds equal.
const SUPPORTED_REVISIONS: &[ProtocolVersion] = &[ProtocolVersion::V_2026_07_28];

/// Tools that neither read nor write the project, so a call of one needs no project root.
const TOOLS_WITHOUT_ROOT: [&str; 2] = ["explain_error", "get_features"];

/// Tools that change the disk although their annotation says they are not destructive, with the reason.
#[cfg(test)]
const NOT_DESTRUCTIVE: [(&str, &str); 1] = [(
    "doctor",
    "it runs the checks of the project, which write build caches and do not replace source files",
)];

/// Why the MCP server could not start or stopped.
#[derive(Debug, thiserror::Error)]
pub enum McpServerError {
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
/// It serves one protocol revision, 2026-07-28. An `initialize` request, which only earlier revisions have, is
/// answered with the error for an unsupported version.
///
/// Every path of a tool call is resolved below one project root. The caller sets it. Without one, the server asks
/// the client for its roots on every tool call that needs it.
#[derive(Clone)]
pub struct SpikardMcp {
    tool_router: ToolRouter<Self>,
    workspace: Option<Arc<Workspace>>,
}

impl SpikardMcp {
    /// Create a server for the project in `workspace`.
    #[must_use]
    pub fn new(workspace: Workspace) -> Self {
        Self::with(Some(Arc::new(workspace)))
    }

    fn with(workspace: Option<Arc<Workspace>>) -> Self {
        Self {
            tool_router: Self::tool_router(),
            workspace,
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
            .ok_or_else(|| server_fault("the tool ran without a project root"))?;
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

    /// Generate WebSocket and SSE handlers from an `AsyncAPI` schema.
    #[tool(
        description = "Generate models, routes, handlers and a test of every channel from an AsyncAPI schema, for Rust, Python, TypeScript or Ruby.",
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
        description = "Generate GraphQL types, resolvers, or schema definitions for a target language. The generator is a preview, outside the stability policy.",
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

    /// Write routes, an `OpenAPI` spec, and a language sidecar for annotated SQL.
    #[tool(
        description = "Preview: write route metadata, an OpenAPI 3.1 document and a language sidecar for annotated SQL queries, as JSON files. It writes no handlers; pass the OpenAPI document to generate_openapi for handler skeletons.",
        output_schema = output_schema::<GenerationResult>(),
        annotations(
            title = "Describe SQL Routes",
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

    /// Export the tool list of an application.
    #[tool(
        description = "Return the MCP tool definitions of the operations of an OpenAPI 3.1 document that have the x-spikard-tool extension, sorted by name, and write nothing.",
        output_schema = output_schema::<ToolExport>(),
        annotations(
            title = "Export Tools",
            read_only_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn export_tools(
        &self,
        Parameters(request): Parameters<ExportToolsRequest>,
    ) -> Result<Json<ToolExport>, ToolError> {
        self.run(move |workspace| operations::export_tools(workspace, &request))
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

    /// Explain an error code.
    #[tool(
        description = "Explain an error code that a Spikard tool or command returned: what it means, how to fix it, and the exit code of the CLI.",
        output_schema = output_schema::<ErrorExplanation>(),
        annotations(
            title = "Explain Error",
            read_only_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    #[allow(clippy::unused_self, reason = "the tool router calls every tool as a method")]
    async fn explain_error(
        &self,
        Parameters(request): Parameters<ExplainErrorRequest>,
    ) -> Result<Json<ErrorExplanation>, ToolError> {
        Ok(Json(operations::explain_error(&request)))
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
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let name = request.name.as_ref();
        if self.workspace.is_some() || TOOLS_WITHOUT_ROOT.contains(&name) || !self.tool_router.has_route(name) {
            return self
                .tool_router
                .call(ToolCallContext::new(self, request, context))
                .await;
        }
        let capabilities = context.client_capabilities();
        let root = roots::workspace_of_client(request.input_responses.as_ref(), capabilities.as_ref());
        match root {
            Ok(ClientRoot::Named(workspace)) => {
                let server = Self::with(Some(Arc::new(workspace)));
                server
                    .tool_router
                    .call(ToolCallContext::new(&server, request, context))
                    .await
            }
            Ok(ClientRoot::Ask(input_required)) => Ok(input_required.into()),
            Err(error) => error.into_call_tool_result(),
        }
    }

    /// Only the pinned revision. rmcp refuses every other one, and `initialize` with it, with the error for an
    /// unsupported version, which names this list.
    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Borrowed(SUPPORTED_REVISIONS)
    }

    fn get_info(&self) -> ServerConfig {
        let mut capabilities = ServerCapabilities::default();
        capabilities.tools = Some(ToolsCapability::default());

        let server_info = Implementation::new("spikard-mcp", env!("CARGO_PKG_VERSION"))
            .with_title("Spikard MCP Server")
            .with_description(
                "Codegen-first MCP server for project scaffolding, schema validation, and code generation.",
            )
            .with_website_url("https://goldziher.github.io/spikard/");

        InitializeResult::new(capabilities)
            .with_server_info(server_info)
            .with_instructions(
                "Use these tools to scaffold new Spikard projects, generate code from API schemas and validate schemas of every kind. If a call fails, `explain_error` returns the meaning of the error code and how to fix it.",
            )
    }
}

/// Start the MCP server over stdio.
///
/// Without a workspace the client has to name the project root, as an MCP root.
///
/// # Errors
///
/// Returns an error if the transport cannot start or fails while serving.
#[allow(clippy::significant_drop_tightening, reason = "`waiting` consumes the service")]
pub async fn start_mcp_server(workspace: Option<Workspace>) -> Result<(), McpServerError> {
    let server = SpikardMcp::with(workspace.map(Arc::new));
    let service = server.serve(stdio()).await.map_err(McpServerError::transport)?;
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
    fn only_the_pinned_revision_is_supported() {
        let supported: Vec<String> = server()
            .supported_protocol_versions()
            .iter()
            .map(ToString::to_string)
            .collect();

        assert_eq!(supported, [spikard_http::mcp::PROTOCOL_REVISION]);
    }

    #[test]
    fn tools_without_a_root_are_tools() {
        let router = SpikardMcp::tool_router();
        for tool in TOOLS_WITHOUT_ROOT {
            assert!(router.has_route(tool), "{tool}");
        }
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
        assert_eq!(with("dry_run").len(), 8);
        // A new project has nothing to compare with.
        let mut generators = with("dry_run");
        generators.retain(|name| name != "init_project");
        assert_eq!(with("check"), generators);
        assert_eq!(with("diff"), generators);
    }
}
