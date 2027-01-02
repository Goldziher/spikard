#![allow(
    clippy::needless_raw_string_hashes,
    clippy::too_many_arguments,
    clippy::similar_names,
    clippy::doc_markdown,
    clippy::uninlined_format_args,
    clippy::redundant_clone,
    reason = "Test file with many GraphQL schemas and test parameters"
)]

//! Source code from `OpenAPI` documents, and fixtures from an `AsyncAPI` document.
//!
//! `openapi_backends` in `spikard-codegen` compares the whole Rust, Python, TypeScript and Ruby output with
//! snapshots. The tests here run or check that output, or cover a construct that no committed snapshot has.
//! They also cover the Elixir preview, which has no snapshots.

#[path = "support/quality.rs"]
mod quality;

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::Result;
use quality::QualityValidator;
use spikard_cli::codegen::{
    CodegenEngine, CodegenOutcome, CodegenRequest, CodegenTargetKind, DtoConfig, NodeDtoStyle, PythonDtoStyle,
    RubyDtoStyle, SchemaKind, TargetLanguage, generate_from_openapi,
};
use tempfile::tempdir;

const SIMPLE_OPENAPI: &str = r##"
openapi: 3.1.0
info:
  title: Example API
  version: "1.0.0"
paths:
  /hello:
    get:
      operationId: helloWorld
      responses:
        "200":
          description: OK
          content:
            application/json:
              schema:
                $ref: "#/components/schemas/HelloResponse"
components:
  schemas:
    HelloResponse:
      type: object
      description: Example greeting payload
      properties:
        message:
          type: string
        count:
          type: integer
          nullable: true
      required:
        - message
"##;

const SIMPLE_ASYNCAPI: &str = r##"
asyncapi: "3.0.0"
info:
  title: Chat API
  version: "1.0.0"
servers:
  primary:
    host: ws.example.com
    protocol: ws
channels:
  /chat:
    messages:
      chatEvent:
        payload:
          type: object
          properties:
            type:
              const: chatEvent
            body:
              type: string
          required:
            - type
            - body
"##;

const INLINE_OBJECT_OPENAPI: &str = r##"
openapi: 3.1.0
info:
  title: Inline API
  version: "1.0.0"
paths:
  /widgets:
    post:
      operationId: createWidget
      requestBody:
        required: true
        content:
          application/json:
            schema:
              type: object
              properties:
                name:
                  type: string
                size:
                  type: integer
                metadata:
                  type: object
                  properties:
                    enabled:
                      type: boolean
                  required:
                    - enabled
              required:
                - name
      responses:
        "201":
          description: Created
          content:
            application/json:
              schema:
                type: object
                properties:
                  id:
                    type: string
                  status:
                    type: string
                required:
                  - id
                  - status
"##;

const TYPED_PARAMETERS_OPENAPI: &str = r##"
openapi: 3.1.0
info:
  title: Typed Parameters API
  version: "1.0.0"
paths:
  /projects/{projectId}/tasks:
    get:
      operationId: listTasks
      parameters:
        - name: projectId
          in: path
          required: true
          schema:
            type: integer
        - name: status
          in: query
          schema:
            type: string
            enum:
              - todo
              - in_progress
              - done
        - name: limit
          in: query
          required: true
          schema:
            type: integer
        - name: includeArchived
          in: query
          schema:
            type: boolean
      responses:
        "200":
          description: OK
          content:
            application/json:
              schema:
                type: object
                properties:
                  ok:
                    type: boolean
                required:
                  - ok
"##;

const ROUTE_SEMANTICS_OPENAPI: &str = r##"
openapi: 3.1.0
info:
  title: Route Semantics API
  version: "1.0.0"
paths:
  /events/{eventId}:
    get:
      operationId: getEvent
      parameters:
        - name: eventId
          in: path
          required: true
          schema:
            type: string
            format: uuid
        - name: status
          in: query
          required: false
          schema:
            type: string
            enum:
              - scheduled
              - cancelled
      responses:
        "200":
          description: OK
          content:
            application/json:
              schema:
                type: object
                properties:
                  ok:
                    type: boolean
                required:
                  - ok
"##;

fn write_temp_file(dir: &Path, name: &str, contents: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, contents).expect("failed to write test fixture");
    path
}

#[test]
fn python_dataclass_models_can_be_created() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "openapi.yaml", SIMPLE_OPENAPI);

    let dto = DtoConfig {
        python: PythonDtoStyle::Dataclass,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Python, &dto)?.code;
    assert_python_class_executes("HelloResponse", &code)?;
    Ok(())
}

#[test]
fn python_msgspec_models_can_be_created() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "openapi.yaml", SIMPLE_OPENAPI);

    let dto = DtoConfig {
        python: PythonDtoStyle::Msgspec,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Python, &dto)?.code;
    assert_python_class_executes("HelloResponse", &code)?;
    Ok(())
}

#[test]
fn ruby_openapi_server_listens_on_the_default_address_of_the_package() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "openapi.yaml", SIMPLE_OPENAPI);

    let code = generate_from_openapi(&schema_path, TargetLanguage::Ruby, &DtoConfig::default())?.code;
    assert!(
        code.contains("APP.run if $PROGRAM_NAME == __FILE__"),
        "expected the app to start when the file is run: {code}"
    );
    assert!(
        !code.contains("0.0.0.0"),
        "expected no address of every interface: {code}"
    );
    Ok(())
}

#[test]
fn python_openapi_generated_code_validates() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "openapi.yaml", SIMPLE_OPENAPI);

    let dto = DtoConfig {
        python: PythonDtoStyle::Dataclass,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Python, &dto)?.code;
    let report = QualityValidator::new(TargetLanguage::Python).validate_all(&code);

    assert!(
        report.is_valid(),
        "generated Python OpenAPI code should validate cleanly: {report}"
    );

    Ok(())
}

#[test]
fn python_openapi_objects_inside_an_inline_body_get_named_models() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "inline_openapi.yaml", INLINE_OBJECT_OPENAPI);

    let dto = DtoConfig {
        python: PythonDtoStyle::Dataclass,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Python, &dto)?.code;
    assert!(
        code.contains("class CreateWidgetRequestMetadata:"),
        "expected nested named model for shaped inline object"
    );

    Ok(())
}

#[test]
fn python_openapi_integer_path_and_optional_boolean_parameters_keep_their_types() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "typed_parameters_openapi.yaml", TYPED_PARAMETERS_OPENAPI);

    let dto = DtoConfig {
        python: PythonDtoStyle::Dataclass,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Python, &dto)?.code;
    assert!(
        code.contains("project_id: int,"),
        "path parameters should preserve integer typing"
    );
    assert!(
        code.contains("includeArchived: Query[bool | None] = Query(default=None)"),
        "optional boolean query parameters should preserve boolean typing"
    );

    Ok(())
}

#[test]
fn typescript_integer_path_and_optional_boolean_parameters_are_converted() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "typed_parameters.yaml", TYPED_PARAMETERS_OPENAPI);

    let dto = DtoConfig {
        node: NodeDtoStyle::Zod,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::TypeScript, &dto)?.code;
    assert!(
        code.contains("projectId: z.coerce.number().int(),"),
        "integer path parameters should be read as numbers"
    );
    assert!(
        code.contains("value === \"true\" ? true : value === \"false\" ? false : value), z.boolean()).optional(),"),
        "boolean query parameters should be read as booleans"
    );

    Ok(())
}

#[test]
fn typescript_openapi_auth_service_example_validates() -> Result<()> {
    let schema_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/schemas/auth-service.openapi.yaml");

    let dto = DtoConfig {
        node: NodeDtoStyle::Zod,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::TypeScript, &dto)?.code;
    let report = QualityValidator::new(TargetLanguage::TypeScript).validate_all(&code);

    assert!(
        report.is_valid(),
        "generated TypeScript auth-service OpenAPI code should validate cleanly: {report}"
    );

    Ok(())
}

#[test]
fn typescript_openapi_array_items_and_inline_union_bodies_get_named_schemas() -> Result<()> {
    let schema_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/schemas/auth-service.openapi.yaml");

    let dto = DtoConfig {
        node: NodeDtoStyle::Zod,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::TypeScript, &dto)?.code;

    assert!(
        code.contains("keys: z.array(ApiKeyListResponseKeysItemSchema).optional(),"),
        "shaped array item objects should remain shaped in zod schemas"
    );
    assert!(
        code.contains(
            "export const IssueTokenRequestSchema = z.union([PasswordGrantRequestSchema, ClientCredentialsGrantRequestSchema, RefreshTokenGrantRequestSchema]);"
        ) && code.contains("_request: TypedRequest<IssueTokenRequest>,"),
        "oneOf request bodies should preserve union types"
    );

    Ok(())
}

#[test]
fn ruby_openapi_objects_inside_an_inline_body_get_named_models() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "inline_openapi.yaml", INLINE_OBJECT_OPENAPI);

    let dto = DtoConfig {
        ruby: RubyDtoStyle::DrySchema,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Ruby, &dto)?.code;
    assert!(
        code.contains("class CreateWidgetRequestMetadata < Dry::Struct"),
        "nested inline objects should get named dry-struct models"
    );
    assert!(
        code.contains("attribute? :metadata, ::CreateWidgetRequestMetadata"),
        "parent model should reference the nested generated model"
    );

    Ok(())
}

#[test]
fn ruby_openapi_reports_a_parameter_the_runtime_does_not_pass() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "route_semantics_openapi.yaml", ROUTE_SEMANTICS_OPENAPI);

    let dto = DtoConfig {
        ruby: RubyDtoStyle::DrySchema,
        ..Default::default()
    };

    let generated = generate_from_openapi(&schema_path, TargetLanguage::Ruby, &dto)?;
    assert!(
        generated.diagnostics.iter().any(|diagnostic| diagnostic
            .message
            .contains("the parameter `status` is not available to the handler")),
        "an optional query parameter cannot be passed and should be reported: {:?}",
        generated.diagnostics
    );

    Ok(())
}

#[test]
fn ruby_openapi_generated_code_validates() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "openapi.yaml", SIMPLE_OPENAPI);

    let dto = DtoConfig {
        ruby: RubyDtoStyle::DrySchema,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Ruby, &dto)?.code;
    let report = QualityValidator::new(TargetLanguage::Ruby).validate_all(&code);

    assert!(
        report.is_valid(),
        "generated Ruby OpenAPI code should validate cleanly: {report}"
    );

    Ok(())
}

#[test]
fn ruby_openapi_auth_service_example_validates() -> Result<()> {
    let schema_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/schemas/auth-service.openapi.yaml");

    let dto = DtoConfig {
        ruby: RubyDtoStyle::DrySchema,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Ruby, &dto)?.code;
    let report = QualityValidator::new(TargetLanguage::Ruby).validate_all(&code);

    assert!(
        report.is_valid(),
        "generated Ruby auth-service OpenAPI code should validate cleanly: {report}"
    );
    assert!(
        code.contains("attribute? :keys, Types::Array.of(::ApiKeyListResponseKeysItem)"),
        "array-of-object properties should use generated named item models"
    );

    Ok(())
}

#[test]
fn elixir_openapi_generation_uses_spikard_router() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "inline_openapi.yaml", INLINE_OBJECT_OPENAPI);

    let code = generate_from_openapi(&schema_path, TargetLanguage::Elixir, &DtoConfig::default())?.code;

    assert!(
        code.contains("use Spikard.Router"),
        "expected Spikard.Router in generated output"
    );
    assert!(
        code.contains("post(\"/widgets\""),
        "expected Elixir route macro for POST endpoint"
    );
    assert!(
        code.contains("request_schema: @create_widget_request_schema"),
        "expected request schema metadata on generated route"
    );
    assert!(
        code.contains("response_schema: @create_widget_response_schema"),
        "expected response schema metadata on generated route"
    );

    Ok(())
}

#[test]
fn elixir_openapi_path_params_use_spikard_router_syntax() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(
        dir.path(),
        "openapi.yaml",
        r##"
openapi: 3.1.0
info:
  title: Users API
  version: "1.0.0"
paths:
  /users/{id}:
    get:
      operationId: getUser
      parameters:
        - in: path
          name: id
          required: true
          schema:
            type: string
      responses:
        "200":
          description: OK
          content:
            application/json:
              schema:
                type: object
                properties:
                  id:
                    type: string
                required:
                  - id
"##,
    );

    let code = generate_from_openapi(&schema_path, TargetLanguage::Elixir, &DtoConfig::default())?.code;
    assert!(code.contains("get(\"/users/:id\""), "expected :param route syntax");
    assert!(
        code.contains("_id = coerce_uuid_param!(Spikard.Request.get_path_param(request, \"id\"), \"id\")")
            || code.contains("_id = Spikard.Request.get_path_param(request, \"id\")"),
        "expected handler to bind path params through generated request access"
    );

    Ok(())
}

#[test]
fn elixir_openapi_handlers_coerce_semantic_parameters() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "route_semantics_openapi.yaml", ROUTE_SEMANTICS_OPENAPI);

    let code = generate_from_openapi(&schema_path, TargetLanguage::Elixir, &DtoConfig::default())?.code;
    assert!(
        code.contains("defp coerce_uuid_param!(value, name) do"),
        "expected UUID coercion helper in generated handler module"
    );
    assert!(
        code.contains("defp coerce_enum_param!(value, name, allowed) do"),
        "expected enum coercion helper in generated handler module"
    );
    assert!(
        code.contains(
            "_event_id = coerce_uuid_param!(Spikard.Request.get_path_param(request, \"eventId\"), \"eventId\")"
        ),
        "expected path params to be coerced through semantic helper"
    );
    assert!(
        code.contains(
            "_status =\n      coerce_enum_param!(Spikard.Request.get_query_param(request, \"status\"), \"status\", ["
        ),
        "expected query params to be coerced through semantic helper"
    );
    assert!(
        code.contains("\"scheduled\"") && code.contains("\"cancelled\""),
        "expected generated enum coercion to preserve allowed values"
    );

    Ok(())
}

#[test]
fn elixir_openapi_generated_code_validates() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "openapi.yaml", SIMPLE_OPENAPI);

    let code = generate_from_openapi(&schema_path, TargetLanguage::Elixir, &DtoConfig::default())?.code;
    let report = QualityValidator::new(TargetLanguage::Elixir).validate_all(&code);

    assert!(
        report.is_valid(),
        "generated Elixir OpenAPI code should validate cleanly: {report}"
    );

    Ok(())
}

#[test]
fn rust_openapi_inline_union_bodies_get_a_named_enum() -> Result<()> {
    let schema_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/schemas/auth-service.openapi.yaml");

    let code = generate_from_openapi(&schema_path, TargetLanguage::Rust, &DtoConfig::default())?.code;

    assert!(
        code.contains("pub enum IssueTokenRequest"),
        "oneOf request bodies should generate a named untagged enum"
    );
    assert!(
        code.contains("PasswordGrantRequest(PasswordGrantRequest)")
            && code.contains("ClientCredentialsGrantRequest(ClientCredentialsGrantRequest)")
            && code.contains("RefreshTokenGrantRequest(RefreshTokenGrantRequest)"),
        "union body enum should preserve component-backed variants"
    );
    assert!(
        code.contains(".request_body::<IssueTokenRequest>()"),
        "route metadata should reference the generated union request body enum"
    );

    Ok(())
}

#[test]
fn rust_openapi_bodies_of_other_crates_take_their_schema_from_schemars() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(
        dir.path(),
        "ids.yaml",
        r##"
openapi: 3.1.0
info: { title: Ids, version: 1.0.0 }
paths:
  /ids:
    post:
      operationId: replaceIds
      requestBody:
        required: true
        content:
          application/json:
            schema: { $ref: "#/components/schemas/Ids" }
      responses:
        "200":
          description: ok
          content:
            application/json:
              schema: { $ref: "#/components/schemas/Count" }
components:
  schemas:
    Ids: { type: array, items: { type: string, format: uuid } }
    Count:
      type: object
      required: [count]
      properties: { count: { type: integer } }
"##,
    );

    let code = generate_from_openapi(&schema_path, TargetLanguage::Rust, &DtoConfig::default())?.code;

    assert!(
        code.contains(".request_schema_json(schemars::schema_for!(Ids).to_value())"),
        "an alias of a type of another crate cannot implement `spikard::Schema`: {code}"
    );
    assert!(code.contains(".response_body::<Count>()"), "{code}");
    assert!(code.contains("spikard::impl_schema!(Count);"), "{code}");
    assert!(!code.contains("impl_schema!(Ids)"), "{code}");
    let report = QualityValidator::new(TargetLanguage::Rust).validate_all(&code);
    assert!(report.is_valid(), "{report}");

    Ok(())
}

#[test]
fn rust_openapi_array_items_get_named_models() -> Result<()> {
    let schema_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/schemas/auth-service.openapi.yaml");

    let code = generate_from_openapi(&schema_path, TargetLanguage::Rust, &DtoConfig::default())?.code;

    assert!(
        code.contains("pub struct ApiKeyListResponseKeysItem"),
        "array item objects should generate named nested Rust structs"
    );
    assert!(
        code.contains("pub keys: Option<Vec<ApiKeyListResponseKeysItem>>"),
        "parent model should reference generated array item structs"
    );

    Ok(())
}

#[test]
fn rust_openapi_auth_service_example_validates() -> Result<()> {
    let schema_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/schemas/auth-service.openapi.yaml");

    let code = generate_from_openapi(&schema_path, TargetLanguage::Rust, &DtoConfig::default())?.code;
    let report = QualityValidator::new(TargetLanguage::Rust).validate_all(&code);

    assert!(
        report.is_valid(),
        "generated Rust auth-service OpenAPI code should validate cleanly: {report}"
    );

    Ok(())
}

#[test]
fn asyncapi_fixture_generation_creates_files() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "asyncapi.yaml", SIMPLE_ASYNCAPI);
    let fixtures_dir = dir.path().join("fixtures");

    let request = CodegenRequest {
        schema_path: schema_path.clone(),
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncFixtures {
            output: fixtures_dir.clone(),
        },
        dto: None,
    };

    let files = match CodegenEngine::execute(request)? {
        CodegenOutcome::Files(files) => files,
        CodegenOutcome::InMemory(_) => panic!("fixture generation should emit files"),
    };

    assert!(!files.is_empty(), "no fixtures generated");
    for asset in files {
        assert!(asset.path.exists(), "missing fixture {}", asset.path.display());
    }

    Ok(())
}

fn assert_python_class_executes(class_name: &str, code: &str) -> Result<()> {
    let dir = tempdir()?;
    let stub_dir = create_python_stub_dir(dir.path())?;
    let module_path = dir.path().join("generated_app.py");
    fs::write(&module_path, code)?;

    let script = format!(
        r#"
import importlib.util
import sys
spec = importlib.util.spec_from_file_location("generated_app", r"{path}")
module = importlib.util.module_from_spec(spec)
sys.modules["generated_app"] = module
spec.loader.exec_module(module)
instance = getattr(module, "{class_name}")(message="hello")
assert instance.message == "hello"
"#,
        path = module_path.display(),
        class_name = class_name
    );

    let pythonpath = pythonpath_value(&stub_dir);
    // The stubs replace `spikard` and `msgspec`, so the test does not build the Python package.
    let status = Command::new("uv")
        .args(["run", "--no-project", "python"])
        .env("PYTHONPATH", pythonpath)
        .arg("-c")
        .arg(script)
        .status()
        .expect("failed to run python");

    assert!(status.success(), "python execution failed");
    Ok(())
}

fn pythonpath_value(stub_dir: &Path) -> OsString {
    let package_path = pythonpath_env();
    env::join_paths([stub_dir, package_path.as_path()]).expect("failed to build PYTHONPATH")
}

fn pythonpath_env() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages/python")
        .canonicalize()
        .expect("failed to resolve python package path")
}

fn create_python_stub_dir(base: &Path) -> Result<PathBuf> {
    let root = base.join("py_stubs");
    let spikard_dir = root.join("spikard");
    fs::create_dir_all(&spikard_dir)?;
    fs::write(
        spikard_dir.join("__init__.py"),
        r#"
class _Param:
    def __class_getitem__(cls, item):
        return cls

    def __init__(self, *args, **kwargs):
        pass

Body = Cookie = Header = Path = Query = _Param

class Request:
    ...

class App:
    def _route(self, *args, **kwargs):
        def decorator(fn):
            return fn
        return decorator

    get = post = put = patch = delete = head = options = trace = _route

    def run(self):
        pass

class Spikard:
    def __call__(self, *args, **kwargs):
        pass

    def route(self, *args, **kwargs):
        def decorator(fn):
            return fn
        return decorator

def route(*args, **kwargs):
    def decorator(fn):
        return fn
    return decorator

def websocket(*args, **kwargs):
    def decorator(fn):
        return fn
    return decorator

def sse(*args, **kwargs):
    def decorator(fn):
        return fn
    return decorator
"#,
    )?;

    fs::write(
        root.join("_spikard.py"),
        r#"
class Response:
    ...

        class StreamingResponse:
            ...
"#,
    )?;

    fs::write(
        root.join("msgspec.py"),
        r#"
class Struct:
    def __init_subclass__(cls, **kwargs):
        pass

    def __init__(self, **kwargs):
        for k, v in kwargs.items():
            setattr(self, k, v)

    def __class_getitem__(cls, item):
        return cls

def field(*args, **kwargs):
    return None

def convert(value, type=None):
    return value

def to_builtins(value):
    return value
"#,
    )?;

    Ok(root)
}

#[test]
fn the_version_and_the_title_stay_inside_the_header_comment() -> Result<()> {
    let dir = tempdir()?;
    let schema = serde_json::json!({
        "openapi": "3.0.0\nBREAK */ out",
        "info": { "title": "Test API\nBREAK */ out", "version": "1.0.0" },
        "paths": {}
    });
    let schema_path = write_temp_file(dir.path(), "version.json", &schema.to_string());

    for language in [
        TargetLanguage::Python,
        TargetLanguage::TypeScript,
        TargetLanguage::Rust,
        TargetLanguage::Ruby,
        TargetLanguage::Php,
    ] {
        let code = generate_from_openapi(&schema_path, language, &DtoConfig::default())?.code;
        let marker = match language {
            TargetLanguage::Python | TargetLanguage::Ruby => "# ",
            TargetLanguage::Php => "* ",
            _ => "// ",
        };
        let lines: Vec<_> = code.lines().filter(|line| line.contains("BREAK")).collect();
        assert!(!lines.is_empty(), "{language:?}:\n{code}");
        for line in lines {
            assert!(line.trim_start().starts_with(marker), "{language:?}: {line}");
            assert!(marker != "* " || !line.contains("*/"), "{language:?}: {line}");
        }
    }

    Ok(())
}

#[test]
fn openapi_parameter_names_are_escaped_or_reported() -> Result<()> {
    let dir = tempdir()?;
    let schema = serde_json::json!({
        "openapi": "3.0.0",
        "info": { "title": "Test API", "version": "1.0.0" },
        "paths": { "/items": { "get": {
            "parameters": [
                { "name": "it's", "in": "query", "required": true, "schema": { "type": "integer" } },
                { "name": "a\\", "in": "query", "schema": { "type": "string" } }
            ],
            "responses": {}
        } } }
    });
    let schema_path = write_temp_file(dir.path(), "quotes.json", &schema.to_string());

    let code = generate_from_openapi(&schema_path, TargetLanguage::TypeScript, &DtoConfig::default())?.code;
    assert!(code.contains(r#""it's": z.coerce.number().int(),"#), "{code}");
    assert!(code.contains(r#""a\\": z.string().optional(),"#), "{code}");

    // Ruby passes a parameter as the keyword argument of the same name, which these cannot be.
    let ruby = generate_from_openapi(&schema_path, TargetLanguage::Ruby, &DtoConfig::default())?;
    assert!(!ruby.code.contains("it's"), "{}", ruby.code);
    for name in ["`it's`", r"`a\`"] {
        assert!(
            ruby.diagnostics
                .iter()
                .any(|diagnostic| diagnostic.message.contains(name)),
            "{name}: {:?}",
            ruby.diagnostics
        );
    }

    Ok(())
}

#[test]
fn python_openapi_handler_names_are_valid() -> Result<()> {
    let dir = tempdir()?;
    let schema = serde_json::json!({
        "openapi": "3.0.0",
        "info": { "title": "Test API", "version": "1.0.0" },
        "paths": { "/user-profiles": {
            "get": { "responses": {} },
            "post": { "operationId": "import", "responses": {} }
        } }
    });
    let schema_path = write_temp_file(dir.path(), "names.json", &schema.to_string());

    let code = generate_from_openapi(&schema_path, TargetLanguage::Python, &DtoConfig::default())?.code;

    assert!(code.contains("async def get_user_profiles("), "{code}");
    assert!(code.contains("async def import_("), "{code}");

    Ok(())
}

#[test]
fn ruby_openapi_paths_and_parameter_names_are_escaped() -> Result<()> {
    let dir = tempdir()?;
    let schema = serde_json::json!({
        "openapi": "3.0.0",
        "info": { "title": "Test API", "version": "1.0.0" },
        "paths": { "/items/it's\\#x": { "get": {
            "parameters": [
                { "name": "it's", "in": "query", "schema": { "type": "integer" } }
            ],
            "responses": { "200": { "description": "ok" } }
        } } }
    });
    let schema_path = write_temp_file(dir.path(), "quotes.json", &schema.to_string());

    let generated = generate_from_openapi(&schema_path, TargetLanguage::Ruby, &DtoConfig::default())?;

    let code = &generated.code;
    assert!(code.contains(r#"APP.get("/items/it's\\\#x""#), "{code}");
    assert!(!code.contains("it's:"), "{code}");
    assert!(
        generated
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("the parameter `it's` is not available")),
        "{:?}",
        generated.diagnostics
    );

    Ok(())
}
