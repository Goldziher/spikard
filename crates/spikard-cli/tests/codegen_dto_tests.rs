#![allow(
    clippy::needless_raw_string_hashes,
    clippy::too_many_arguments,
    clippy::similar_names,
    clippy::doc_markdown,
    clippy::uninlined_format_args,
    clippy::redundant_clone,
    reason = "Test file with many GraphQL schemas and test parameters"
)]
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

const ALLOF_OPENAPI: &str = r##"
openapi: 3.1.0
info:
  title: Errors API
  version: "1.0.0"
paths: {}
components:
  schemas:
    BaseError:
      type: object
      properties:
        title:
          type: string
        status:
          type: integer
      required:
        - title
        - status
    AuthError:
      allOf:
        - $ref: "#/components/schemas/BaseError"
        - type: object
          properties:
            detail:
              type: string
          required:
            - detail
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

const STRING_FORMATS_OPENAPI: &str = r##"
openapi: 3.1.0
info:
  title: String Formats API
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
                    format: uuid
                  startsAt:
                    type: string
                    format: date-time
                  eventDate:
                    type: string
                    format: date
                  rawPayload:
                    type: string
                    format: byte
                required:
                  - id
                  - startsAt
                  - eventDate
                  - rawPayload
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
fn python_dataclass_generation_emits_dataclasses() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "openapi.yaml", SIMPLE_OPENAPI);

    let dto = DtoConfig {
        python: PythonDtoStyle::Dataclass,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Python, &dto)?.code;
    assert!(code.contains("@dataclass"), "expected dataclass annotation");
    assert!(code.contains("class HelloResponse"), "expected response class");
    assert!(code.contains("slots=True"), "dataclasses should enable slots");
    assert_python_class_executes("HelloResponse", &code)?;
    Ok(())
}

#[test]
fn python_msgspec_generation_emits_structs() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "openapi.yaml", SIMPLE_OPENAPI);

    let dto = DtoConfig {
        python: PythonDtoStyle::Msgspec,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Python, &dto)?.code;
    assert!(
        code.contains("class HelloResponse(msgspec.Struct, kw_only=True, omit_defaults=True)"),
        "msgspec struct not generated"
    );
    assert!(code.contains("import msgspec"), "msgspec import missing");
    assert_python_class_executes("HelloResponse", &code)?;
    Ok(())
}

#[test]
fn python_nullable_properties_emit_optional_union() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "openapi.yaml", SIMPLE_OPENAPI);

    let dto = DtoConfig {
        python: PythonDtoStyle::Dataclass,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Python, &dto)?.code;
    assert!(
        code.contains("count: int | None = None"),
        "expected nullable optional dataclass field"
    );
    Ok(())
}

#[test]
fn python_openapi_generation_registers_routes_and_starts_the_app() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "openapi.yaml", SIMPLE_OPENAPI);

    let dto = DtoConfig {
        python: PythonDtoStyle::Dataclass,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Python, &dto)?.code;
    assert!(
        code.contains("app = App()\n\n\n@app.get(\"/hello\")\nasync def hello_world() -> HelloResponse:"),
        "expected the route on the App of the package"
    );
    assert!(
        code.ends_with("if __name__ == \"__main__\":\n    app.run()\n"),
        "expected the app to start when the file is run"
    );
    Ok(())
}

#[test]
fn python_openapi_all_of_models_merge_object_fields() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "allof_openapi.yaml", ALLOF_OPENAPI);

    let dto = DtoConfig {
        python: PythonDtoStyle::Dataclass,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Python, &dto)?.code;
    assert!(code.contains("class AuthError"), "expected composed model class");
    assert!(code.contains("title: str"), "expected inherited required field");
    assert!(code.contains("status: int"), "expected inherited integer field");
    assert!(code.contains("detail: str"), "expected composed field");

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
    let report = QualityValidator::new(TargetLanguage::Python)
        .validate_all(&code)
        .expect("python openapi validation should run");

    assert!(
        report.is_valid(),
        "generated Python OpenAPI code should validate cleanly: {report}"
    );

    Ok(())
}

#[test]
fn python_openapi_inline_objects_generate_named_models() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "inline_openapi.yaml", INLINE_OBJECT_OPENAPI);

    let dto = DtoConfig {
        python: PythonDtoStyle::Dataclass,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Python, &dto)?.code;
    assert!(
        code.contains("class CreateWidgetRequest:"),
        "expected named request body model"
    );
    assert!(
        code.contains("class CreateWidgetRequestMetadata:"),
        "expected nested named model for shaped inline object"
    );
    assert!(
        code.contains("body: CreateWidgetRequest,"),
        "route signature should use generated request body model"
    );
    assert!(
        code.contains(") -> CreateWidgetResponse201:"),
        "route return type should use generated response body model"
    );

    Ok(())
}

#[test]
fn python_openapi_component_inline_objects_generate_named_models() -> Result<()> {
    let schema_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/openapi_schemas/complex_nested.json");

    let dto = DtoConfig {
        python: PythonDtoStyle::Dataclass,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Python, &dto)?.code;
    assert!(
        code.contains("class OrganizationSettingsIntegrations:"),
        "expected named model for nested component object"
    );
    assert!(
        code.contains("integrations: OrganizationSettingsIntegrations | None = None"),
        "component field should use generated nested model"
    );
    assert!(
        code.contains("class OrganizationSettingsNotifications:"),
        "expected named model for additional nested component object"
    );
    assert!(
        code.contains("notifications: OrganizationSettingsNotifications | None = None"),
        "nested notifications object should use generated model"
    );
    assert!(
        code.contains("metadata: ProjectMetadata | None = None"),
        "shaped metadata should use a generated nested model"
    );
    assert!(
        code.contains("customFields: dict[str, Any] | None = None"),
        "free-form nested leaves should remain dicts, under the name on the wire"
    );

    Ok(())
}

#[test]
fn python_openapi_parameters_preserve_schema_types() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "typed_parameters_openapi.yaml", TYPED_PARAMETERS_OPENAPI);

    let dto = DtoConfig {
        python: PythonDtoStyle::Dataclass,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Python, &dto)?.code;
    assert!(
        code.contains("ListTasksStatus: TypeAlias = Literal[\"todo\", \"in_progress\", \"done\"]"),
        "expected a named Literal for the values of an enum parameter"
    );
    assert!(
        code.contains("project_id: int,"),
        "path parameters should preserve integer typing"
    );
    assert!(
        code.contains("status: Query[ListTasksStatus | None] = Query(default=None)"),
        "optional enum query parameters should use the named Literal"
    );
    assert!(
        code.contains("limit: Query[int]"),
        "required integer query parameters should preserve integer typing"
    );
    assert!(
        code.contains("includeArchived: Query[bool | None] = Query(default=None)"),
        "optional boolean query parameters should preserve boolean typing"
    );

    Ok(())
}

#[test]
fn python_openapi_string_formats_use_semantic_types() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "string_formats_openapi.yaml", STRING_FORMATS_OPENAPI);

    let dto = DtoConfig {
        python: PythonDtoStyle::Dataclass,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Python, &dto)?.code;
    assert!(
        code.contains("import datetime as dt"),
        "expected datetime imports for date/date-time schemas"
    );
    assert!(
        code.contains("from uuid import UUID"),
        "expected UUID import for uuid-formatted schemas"
    );
    assert!(
        code.contains("event_id: UUID,"),
        "uuid path parameters should use UUID typing"
    );
    assert!(code.contains("id: UUID"), "uuid schema fields should use UUID typing");
    assert!(
        code.contains("startsAt: dt.datetime"),
        "date-time schema fields should use datetime typing"
    );
    assert!(
        code.contains("eventDate: dt.date"),
        "date schema fields should use date typing"
    );
    assert!(
        code.contains("rawPayload: bytes"),
        "byte-formatted string fields should use bytes typing"
    );

    Ok(())
}

#[test]
fn node_generation_uses_zod_schemas() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "openapi.yaml", SIMPLE_OPENAPI);

    let dto = DtoConfig {
        node: NodeDtoStyle::Zod,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::TypeScript, &dto)?.code;
    assert!(
        code.contains("import { z } from \"zod\""),
        "expected Zod import in generated code"
    );
    assert!(
        code.contains("export const HelloResponseSchema = z.object"),
        "expected inferred schema"
    );
    Ok(())
}

#[test]
fn typescript_nullable_properties_emit_nullable_optional_schemas() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "openapi.yaml", SIMPLE_OPENAPI);

    let dto = DtoConfig {
        node: NodeDtoStyle::Zod,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::TypeScript, &dto)?.code;
    assert!(
        code.contains("  count: z.number().int().nullable().optional(),"),
        "expected nullable + optional zod chain"
    );
    Ok(())
}

#[test]
fn typescript_route_parameters_preserve_schema_types() -> Result<()> {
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
        code.contains("export const ListTasksStatusSchema = z.enum([\"todo\", \"in_progress\", \"done\"]);")
            && code.contains("status: ListTasksStatusSchema.optional(),"),
        "enum query parameters should only accept the values of the document"
    );
    assert!(
        code.contains("value === \"true\" ? true : value === \"false\" ? false : value), z.boolean()).optional(),"),
        "boolean query parameters should be read as booleans"
    );
    assert!(
        code.contains("params: ListTasksParamsSchema,") && code.contains("query: ListTasksQuerySchema,"),
        "the route should use the parameter schemas"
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
    let report = QualityValidator::new(TargetLanguage::TypeScript)
        .validate_all(&code)
        .expect("typescript openapi validation should run");

    assert!(
        report.is_valid(),
        "generated TypeScript auth-service OpenAPI code should validate cleanly: {report}"
    );
    assert!(
        code.contains("_request: TypedRequest<GenerateApiKeyRequest>,") && !code.contains("TypedRequest<z."),
        "route body generics should use TypeScript types, not zod expressions"
    );

    Ok(())
}

#[test]
fn typescript_openapi_auth_service_preserves_semantic_zod_and_union_bodies() -> Result<()> {
    let schema_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/schemas/auth-service.openapi.yaml");

    let dto = DtoConfig {
        node: NodeDtoStyle::Zod,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::TypeScript, &dto)?.code;

    assert!(
        code.contains("  createdAt: z.string().datetime({ offset: true }),"),
        "date-time fields should emit semantic zod validators"
    );
    assert!(
        code.contains("keys: z.array(ApiKeyListResponseKeysItemSchema).optional(),"),
        "shaped array item objects should remain shaped in zod schemas"
    );
    assert!(
        code.contains("pagination: ApiKeyListResponsePaginationSchema.optional(),"),
        "nested object properties should remain shaped in zod schemas"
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
fn ruby_generation_uses_dry_structs() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "openapi.yaml", SIMPLE_OPENAPI);

    let dto = DtoConfig {
        ruby: RubyDtoStyle::DrySchema,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Ruby, &dto)?.code;
    assert!(
        code.contains("class HelloResponse < Dry::Struct"),
        "expected Dry::Struct model"
    );
    Ok(())
}

#[test]
fn ruby_openapi_inline_objects_generate_named_models() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "inline_openapi.yaml", INLINE_OBJECT_OPENAPI);

    let dto = DtoConfig {
        ruby: RubyDtoStyle::DrySchema,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Ruby, &dto)?.code;
    assert!(
        code.contains("class CreateWidgetRequest < Dry::Struct"),
        "expected named dry-struct request body model"
    );
    assert!(
        code.contains("class CreateWidgetResponse201 < Dry::Struct"),
        "expected named dry-struct response body model"
    );
    assert!(
        code.contains("class CreateWidgetRequestMetadata < Dry::Struct"),
        "nested inline objects should get named dry-struct models"
    );
    assert!(
        code.contains("attribute? :metadata, ::CreateWidgetRequestMetadata"),
        "parent model should reference the nested generated model"
    );
    assert!(
        code.contains("APP.post(\"/widgets\", body: CreateWidgetRequest) do |body|"),
        "the route should validate the body with the generated request model"
    );
    assert!(
        code.contains("# The documented status is 201."),
        "handler docs should name the documented status"
    );

    Ok(())
}

#[test]
fn ruby_openapi_component_inline_objects_generate_named_models() -> Result<()> {
    let schema_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/openapi_schemas/complex_nested.json");

    let dto = DtoConfig {
        ruby: RubyDtoStyle::DrySchema,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Ruby, &dto)?.code;
    assert!(
        code.contains("class OrganizationSettingsIntegrations < Dry::Struct"),
        "expected named model for nested component object"
    );
    assert!(
        code.contains("attribute? :integrations, ::OrganizationSettingsIntegrations"),
        "component field should reference generated nested model"
    );
    assert!(
        code.contains("class OrganizationSettingsNotifications < Dry::Struct"),
        "expected named model for additional nested component object"
    );
    assert!(
        code.contains("attribute? :notifications, ::OrganizationSettingsNotifications"),
        "nested notifications object should reference generated model"
    );
    assert!(
        code.contains("attribute? :customFields, Types::Hash.map(Types::Coercible::String, Types::Any)"),
        "free-form nested leaves should remain hashes"
    );

    Ok(())
}

#[test]
fn ruby_openapi_string_formats_and_enums_use_semantic_types() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "string_formats_openapi.yaml", STRING_FORMATS_OPENAPI);

    let dto = DtoConfig {
        ruby: RubyDtoStyle::DrySchema,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Ruby, &dto)?.code;
    assert!(
        code.contains("attribute :id, Types::String"),
        "Ruby has no UUID type, so uuid schema fields should be strings"
    );
    assert!(
        code.contains("attribute :startsAt, Types::JSON::DateTime"),
        "date-time schema fields should use semantic datetime type"
    );
    assert!(
        code.contains("attribute :eventDate, Types::JSON::Date"),
        "date schema fields should use semantic date type"
    );

    Ok(())
}

#[test]
fn ruby_openapi_routes_take_the_parameters_the_runtime_passes() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "route_semantics_openapi.yaml", ROUTE_SEMANTICS_OPENAPI);

    let dto = DtoConfig {
        ruby: RubyDtoStyle::DrySchema,
        ..Default::default()
    };

    let generated = generate_from_openapi(&schema_path, TargetLanguage::Ruby, &dto)?;
    assert!(
        generated
            .code
            .contains("APP.get(\"/events/{event_id}\") do |event_id:|\n  Handlers.get_event(event_id: event_id)"),
        "the route should pass the path parameter to the handler"
    );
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
fn ruby_openapi_string_enums_use_dry_enum_types() -> Result<()> {
    let schema_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/openapi_schemas/complex_nested.json");

    let dto = DtoConfig {
        ruby: RubyDtoStyle::DrySchema,
        ..Default::default()
    };

    let code = generate_from_openapi(&schema_path, TargetLanguage::Ruby, &dto)?.code;
    assert!(
        code.contains("OrganizationType = Types::String.enum(\"startup\", \"enterprise\", \"nonprofit\", \"educational\", \"personal\")"),
        "string enums should use dry-types enum constraints"
    );
    assert!(
        code.contains("TaskPriority = Types::String.enum(\"low\", \"medium\", \"high\", \"critical\")"),
        "additional enums should use dry-types enum constraints"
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
    let report = QualityValidator::new(TargetLanguage::Ruby)
        .validate_all(&code)
        .expect("ruby openapi validation should run");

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
    let report = QualityValidator::new(TargetLanguage::Ruby)
        .validate_all(&code)
        .expect("ruby openapi validation should run");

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
    let report = QualityValidator::new(TargetLanguage::Elixir)
        .validate_all(&code)
        .expect("elixir openapi validation should run");

    assert!(
        report.is_valid(),
        "generated Elixir OpenAPI code should validate cleanly: {report}"
    );

    Ok(())
}

#[test]
fn rust_generation_uses_spikard_app() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "openapi.yaml", SIMPLE_OPENAPI);

    let dto = DtoConfig::default();
    let code = generate_from_openapi(&schema_path, TargetLanguage::Rust, &dto)?.code;
    assert!(
        code.contains("use spikard::{App, AppError"),
        "expected Spikard App import in Rust output"
    );
    assert!(
        code.contains("RouteBuilder::new(Method::Get, \"/hello\")"),
        "expected route registration using Spikard builder"
    );
    Ok(())
}

#[test]
fn rust_openapi_auth_service_preserves_named_inline_and_union_request_bodies() -> Result<()> {
    let schema_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/schemas/auth-service.openapi.yaml");

    let code = generate_from_openapi(&schema_path, TargetLanguage::Rust, &DtoConfig::default())?.code;

    assert!(
        code.contains("pub struct GenerateApiKeyRequest"),
        "inline object request bodies should generate named Rust structs"
    );
    assert!(
        code.contains(".request_body::<GenerateApiKeyRequest>()"),
        "route metadata should reference the generated inline request body struct"
    );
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
fn rust_openapi_auth_service_generates_named_nested_component_models() -> Result<()> {
    let schema_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/schemas/auth-service.openapi.yaml");

    let code = generate_from_openapi(&schema_path, TargetLanguage::Rust, &DtoConfig::default())?.code;

    assert!(
        code.contains("pub struct ApiKeyListResponseKeysItem"),
        "array item objects should generate named nested Rust structs"
    );
    assert!(
        code.contains("pub struct ApiKeyListResponsePagination"),
        "nested object properties should generate named Rust structs"
    );
    assert!(
        code.contains("pub keys: Option<Vec<ApiKeyListResponseKeysItem>>"),
        "parent model should reference generated array item structs"
    );
    assert!(
        code.contains("pub pagination: Option<ApiKeyListResponsePagination>"),
        "parent model should reference generated nested object structs"
    );

    Ok(())
}

#[test]
fn rust_openapi_auth_service_example_validates() -> Result<()> {
    let schema_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/schemas/auth-service.openapi.yaml");

    let code = generate_from_openapi(&schema_path, TargetLanguage::Rust, &DtoConfig::default())?.code;
    let report = QualityValidator::new(TargetLanguage::Rust)
        .validate_all(&code)
        .expect("rust openapi validation should run");

    assert!(
        report.is_valid(),
        "generated Rust auth-service OpenAPI code should validate cleanly: {report}"
    );

    Ok(())
}

#[test]
fn rust_openapi_string_formats_use_semantic_types() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "string_formats_openapi.yaml", STRING_FORMATS_OPENAPI);

    let code = generate_from_openapi(&schema_path, TargetLanguage::Rust, &DtoConfig::default())?.code;

    assert!(
        code.contains("pub id: uuid::Uuid"),
        "uuid schema fields should use uuid::Uuid"
    );
    assert!(
        code.contains("pub starts_at: chrono::DateTime<chrono::Utc>"),
        "date-time schema fields should use chrono::DateTime<Utc>"
    );
    assert!(
        code.contains("pub event_date: chrono::NaiveDate"),
        "date schema fields should use chrono::NaiveDate"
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

#[test]
fn asyncapi_test_app_generation_writes_python_handler() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "asyncapi.yaml", SIMPLE_ASYNCAPI);
    let output = dir.path().join("app.py");

    let request = CodegenRequest {
        schema_path,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncTestApp {
            language: TargetLanguage::Python,
            output: output.clone(),
        },
        dto: None,
    };

    let files = match CodegenEngine::execute(request)? {
        CodegenOutcome::Files(files) => files,
        CodegenOutcome::InMemory(_) => panic!("test app generation should emit files"),
    };

    assert_eq!(files.len(), 1, "expected single asset");
    assert!(output.exists(), "test app file missing");
    let contents = fs::read_to_string(output)?;
    assert!(
        contents.contains("async def handle_websocket"),
        "expected websocket handler in generated app"
    );
    compile_python_file(&contents)?;

    Ok(())
}

#[test]
fn asyncapi_test_app_generation_writes_node_handler() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "asyncapi.yaml", SIMPLE_ASYNCAPI);
    let output = dir.path().join("app.ts");

    let request = CodegenRequest {
        schema_path,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncTestApp {
            language: TargetLanguage::TypeScript,
            output: output.clone(),
        },
        dto: None,
    };

    let files = match CodegenEngine::execute(request)? {
        CodegenOutcome::Files(files) => files,
        CodegenOutcome::InMemory(_) => panic!("test app generation should emit files"),
    };

    assert_eq!(files.len(), 1, "expected single asset");
    assert!(output.exists(), "Node test app file missing");
    let contents = fs::read_to_string(output)?;
    assert!(
        contents.contains("async function handleWebSocket"),
        "expected websocket handler in Node app"
    );

    Ok(())
}

#[test]
fn asyncapi_test_app_generation_writes_ruby_handler() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "asyncapi.yaml", SIMPLE_ASYNCAPI);
    let output = dir.path().join("app.rb");

    let request = CodegenRequest {
        schema_path,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncTestApp {
            language: TargetLanguage::Ruby,
            output: output.clone(),
        },
        dto: None,
    };

    let files = match CodegenEngine::execute(request)? {
        CodegenOutcome::Files(files) => files,
        CodegenOutcome::InMemory(_) => panic!("test app generation should emit files"),
    };

    assert_eq!(files.len(), 1, "expected single asset");
    assert!(output.exists(), "Ruby test app file missing");
    let contents = fs::read_to_string(output)?;
    assert!(
        contents.contains("def handle_websocket"),
        "expected websocket handler in Ruby app"
    );
    assert!(
        contents.contains("require 'faye/websocket'"),
        "expected faye-websocket dependency in Ruby app"
    );

    Ok(())
}

#[test]
fn asyncapi_handler_generation_writes_rust_scaffold() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "asyncapi.yaml", SIMPLE_ASYNCAPI);
    let output = dir.path().join("handlers.rs");

    let request = CodegenRequest {
        schema_path,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncHandlers {
            language: TargetLanguage::Rust,
            output: output.clone(),
        },
        dto: None,
    };

    match CodegenEngine::execute(request)? {
        CodegenOutcome::Files(_) => {
            let contents = fs::read_to_string(&output)?;
            assert!(
                contents.contains("use serde::{Deserialize, Serialize};"),
                "expected serde imports for typed websocket payloads"
            );
            assert!(
                contents.contains("use spikard::{App, WebSocketHandler};"),
                "expected WebSocket handler import in Rust scaffold"
            );
            assert!(
                contents.contains("pub struct ") && contents.contains("Payload"),
                "expected generated websocket payload struct"
            );
            assert!(
                contents.contains("let parsed: ")
                    && contents.contains("Payload = serde_json::from_value(message).ok()?;"),
                "expected typed websocket payload parsing"
            );
            assert!(
                contents.contains("app.websocket(\"/chat\", ChatWebSocketHandler);"),
                "expected websocket registration"
            );
        }
        CodegenOutcome::InMemory(_) => panic!("Rust handler generation should emit files"),
    }

    Ok(())
}

#[test]
fn asyncapi_handler_generation_writes_php_typed_scaffold() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "asyncapi.yaml", SIMPLE_ASYNCAPI);
    let output = dir.path().join("handlers.php");

    let request = CodegenRequest {
        schema_path,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncHandlers {
            language: TargetLanguage::Php,
            output: output.clone(),
        },
        dto: None,
    };

    match CodegenEngine::execute(request)? {
        CodegenOutcome::Files(_) => {
            let contents = fs::read_to_string(&output)?;
            assert!(contents.contains("<?php"), "expected PHP file header");
            assert!(
                contents.contains("implements WebSocketHandlerInterface"),
                "expected websocket handler interface"
            );
            assert!(
                contents.contains("fromArray($payload)"),
                "expected generated typed payload parsing"
            );
            assert!(
                contents.contains("expectStringEnum($payload, \"type\""),
                "expected const discriminator validation"
            );
            let report = QualityValidator::new(TargetLanguage::Php)
                .validate_all(&contents)
                .expect("php asyncapi validation should run");
            assert!(
                report.is_valid(),
                "generated PHP AsyncAPI code should validate cleanly: {report}"
            );
        }
        CodegenOutcome::InMemory(_) => panic!("PHP handler generation should emit files"),
    }

    Ok(())
}

#[test]
fn asyncapi_handler_generation_writes_ruby_typed_scaffold() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "asyncapi.yaml", SIMPLE_ASYNCAPI);
    let output = dir.path().join("handlers.rb");

    let request = CodegenRequest {
        schema_path,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncHandlers {
            language: TargetLanguage::Ruby,
            output: output.clone(),
        },
        dto: None,
    };

    match CodegenEngine::execute(request)? {
        CodegenOutcome::Files(_) => {
            let contents = fs::read_to_string(&output)?;
            assert!(
                contents.contains("class ChatHandler < Spikard::WebSocketHandler"),
                "expected ruby websocket base class"
            );
            assert!(
                contents.contains("AsyncApiTypes::") && contents.contains(".from_h(payload)"),
                "expected generated typed payload parsing"
            );
            assert!(
                contents.contains("Assertions.expect_string_enum(payload, :type"),
                "expected const discriminator validation"
            );
            QualityValidator::new(TargetLanguage::Ruby)
                .validate_syntax(&contents)
                .expect("ruby asyncapi syntax validation should pass");
            QualityValidator::new(TargetLanguage::Ruby)
                .validate_lint(&contents)
                .expect("ruby asyncapi lint validation should pass");
        }
        CodegenOutcome::InMemory(_) => panic!("Ruby handler generation should emit files"),
    }

    Ok(())
}

#[test]
fn asyncapi_handler_generation_writes_python_typed_scaffold() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "asyncapi.yaml", SIMPLE_ASYNCAPI);
    let output = dir.path().join("handlers.py");

    let request = CodegenRequest {
        schema_path,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncHandlers {
            language: TargetLanguage::Python,
            output: output.clone(),
        },
        dto: None,
    };

    match CodegenEngine::execute(request)? {
        CodegenOutcome::Files(_) => {
            let contents = fs::read_to_string(&output)?;
            assert!(contents.contains("import msgspec"), "expected msgspec import");
            assert!(
                contents.contains("Payload(msgspec.Struct"),
                "expected generated payload model"
            );
            assert!(
                contents.contains("parsed: ") && contents.contains("msgspec.convert(message, type="),
                "expected typed websocket parsing"
            );
            compile_python_file(&contents)?;
        }
        CodegenOutcome::InMemory(_) => panic!("Python handler generation should emit files"),
    }

    Ok(())
}

#[test]
fn asyncapi_handler_generation_writes_typescript_typed_scaffold() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "asyncapi.yaml", SIMPLE_ASYNCAPI);
    let output = dir.path().join("handlers.ts");

    let request = CodegenRequest {
        schema_path,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncHandlers {
            language: TargetLanguage::TypeScript,
            output: output.clone(),
        },
        dto: None,
    };

    match CodegenEngine::execute(request)? {
        CodegenOutcome::Files(_) => {
            let contents = fs::read_to_string(&output)?;
            assert!(contents.contains("Schema = z.object"), "expected generated zod schema");
            assert!(
                contents.contains("async function handleChat("),
                "expected PascalCase-based handler naming"
            );
            assert!(
                contents.contains(".parse(message);"),
                "expected typed websocket parsing"
            );
            let report = QualityValidator::new(TargetLanguage::TypeScript)
                .validate_all(&contents)
                .expect("typescript asyncapi validation should run");
            assert!(
                report.is_valid(),
                "generated TypeScript AsyncAPI code should validate cleanly: {report}"
            );
        }
        CodegenOutcome::InMemory(_) => panic!("TypeScript handler generation should emit files"),
    }

    Ok(())
}

#[test]
fn asyncapi_handler_generation_writes_elixir_typed_scaffold() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = write_temp_file(dir.path(), "asyncapi.yaml", SIMPLE_ASYNCAPI);
    let output = dir.path().join("handlers.ex");

    let request = CodegenRequest {
        schema_path,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncHandlers {
            language: TargetLanguage::Elixir,
            output: output.clone(),
        },
        dto: None,
    };

    match CodegenEngine::execute(request)? {
        CodegenOutcome::Files(_) => {
            let contents = fs::read_to_string(&output)?;
            assert!(
                contents.contains("use Spikard.WebSocket"),
                "expected websocket behaviour usage"
            );
            assert!(
                contents.contains("defmodule AsyncApiTypes.") && contents.contains("Payload do"),
                "expected generated Elixir payload module"
            );
            assert!(
                contents.contains("def websocket_routes do"),
                "expected generated route metadata helper"
            );
            let report = QualityValidator::new(TargetLanguage::Elixir)
                .validate_all(&contents)
                .expect("elixir asyncapi validation should run");
            assert!(
                report.is_valid(),
                "generated Elixir AsyncAPI code should validate cleanly: {report}"
            );
        }
        CodegenOutcome::InMemory(_) => panic!("Elixir handler generation should emit files"),
    }

    Ok(())
}

#[test]
fn asyncapi_chat_service_example_generates_php_typed_scaffold() -> Result<()> {
    let dir = tempdir()?;
    let schema_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/schemas/chat-service.asyncapi.yaml");
    let output = dir.path().join("chat_handlers.php");

    let request = CodegenRequest {
        schema_path,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncHandlers {
            language: TargetLanguage::Php,
            output: output.clone(),
        },
        dto: None,
    };

    match CodegenEngine::execute(request)? {
        CodegenOutcome::Files(_) => {
            let contents = fs::read_to_string(&output)?;
            assert!(
                contents.contains("interface ChatMessage"),
                "expected typed channel union interface for multi-message channel"
            );
            assert!(
                contents.contains("::matches($payload)"),
                "expected discriminator-based payload selection"
            );
            let report = QualityValidator::new(TargetLanguage::Php)
                .validate_all(&contents)
                .expect("php asyncapi example validation should run");
            assert!(
                report.is_valid(),
                "generated PHP AsyncAPI example should validate cleanly: {report}"
            );
        }
        CodegenOutcome::InMemory(_) => panic!("PHP handler generation should emit files"),
    }

    Ok(())
}

#[test]
fn asyncapi_chat_service_example_generates_elixir_typed_scaffold() -> Result<()> {
    let dir = tempdir()?;
    let schema_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/schemas/chat-service.asyncapi.yaml");
    let output = dir.path().join("chat_handlers.ex");

    let request = CodegenRequest {
        schema_path,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncHandlers {
            language: TargetLanguage::Elixir,
            output: output.clone(),
        },
        dto: None,
    };

    match CodegenEngine::execute(request)? {
        CodegenOutcome::Files(_) => {
            let contents = fs::read_to_string(&output)?;
            assert!(
                contents.contains("Enum.find_value(@payload_modules"),
                "expected discriminator-based payload selection"
            );
            assert!(
                contents.contains("defmodule ChatWebSocketHandler do"),
                "expected runtime-aligned websocket handler scaffold"
            );
            let report = QualityValidator::new(TargetLanguage::Elixir)
                .validate_all(&contents)
                .expect("elixir asyncapi example validation should run");
            assert!(
                report.is_valid(),
                "generated Elixir AsyncAPI example should validate cleanly: {report}"
            );
        }
        CodegenOutcome::InMemory(_) => panic!("Elixir handler generation should emit files"),
    }

    Ok(())
}

#[test]
fn asyncapi_chat_service_example_generates_ruby_typed_scaffold() -> Result<()> {
    let dir = tempdir()?;
    let schema_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/schemas/chat-service.asyncapi.yaml");
    let output = dir.path().join("chat_handlers.rb");

    let request = CodegenRequest {
        schema_path,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncHandlers {
            language: TargetLanguage::Ruby,
            output: output.clone(),
        },
        dto: None,
    };

    match CodegenEngine::execute(request)? {
        CodegenOutcome::Files(_) => {
            let contents = fs::read_to_string(&output)?;
            assert!(
                contents.contains(".matches?(payload)"),
                "expected discriminator-based payload selection"
            );
            assert!(
                contents.contains("class ChatHandler < Spikard::WebSocketHandler"),
                "expected runtime-aligned websocket handler scaffold"
            );
            QualityValidator::new(TargetLanguage::Ruby)
                .validate_syntax(&contents)
                .expect("ruby asyncapi example syntax validation should pass");
            QualityValidator::new(TargetLanguage::Ruby)
                .validate_lint(&contents)
                .expect("ruby asyncapi example lint validation should pass");
        }
        CodegenOutcome::InMemory(_) => panic!("Ruby handler generation should emit files"),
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
    let status = Command::new("uv")
        .args(["run", "python"])
        .env("PYTHONPATH", pythonpath)
        .arg("-c")
        .arg(script)
        .status()
        .expect("failed to run python");

    assert!(status.success(), "python execution failed");
    Ok(())
}

fn compile_python_file(code: &str) -> Result<()> {
    let dir = tempdir()?;
    let stub_dir = create_python_stub_dir(dir.path())?;
    let module_path = dir.path().join("async_app.py");
    fs::write(&module_path, code)?;
    let pythonpath = pythonpath_value(&stub_dir);
    let status = Command::new("uv")
        .args(["run", "python"])
        .env("PYTHONPATH", pythonpath)
        .arg("-m")
        .arg("py_compile")
        .arg(&module_path)
        .status()
        .expect("failed to run python");
    assert!(status.success(), "python compilation failed");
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
fn an_openapi_header_stays_inside_its_comment() -> Result<()> {
    let dir = tempdir()?;
    let schema = serde_json::json!({
        "openapi": "3.0.0\nBREAK */ out",
        "info": { "title": "Test API\nBREAK */ out", "version": "1.0.0" },
        "paths": {}
    });
    let schema_path = write_temp_file(dir.path(), "version.json", &schema.to_string());

    for (language, marker) in [
        (TargetLanguage::Python, "#"),
        (TargetLanguage::TypeScript, "//"),
        (TargetLanguage::Rust, "//"),
        (TargetLanguage::Ruby, "#"),
        (TargetLanguage::Php, "* BREAK *\\/ out"),
    ] {
        let code = generate_from_openapi(&schema_path, language, &DtoConfig::default())?.code;
        let lines: Vec<_> = code.lines().filter(|line| line.contains("BREAK")).collect();
        assert!(!lines.is_empty(), "{language:?}:\n{code}");
        for line in lines {
            assert!(line.trim_start().starts_with(marker), "{language:?}:\n{code}");
        }
    }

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

#[test]
fn python_openapi_handler_names_are_valid() -> Result<()> {
    let dir = tempdir()?;
    let schema = serde_json::json!({
        "openapi": "3.0.0",
        "info": { "title": "Test API", "version": "1.0.0" },
        "paths": { "/user-profiles": {
            "get": { "responses": { "200": { "description": "ok" } } },
            "post": { "operationId": "import", "responses": { "200": { "description": "ok" } } }
        } }
    });
    let schema_path = write_temp_file(dir.path(), "names.json", &schema.to_string());

    let code = generate_from_openapi(&schema_path, TargetLanguage::Python, &DtoConfig::default())?.code;

    assert!(code.contains("async def get_user_profiles("), "{code}");
    assert!(code.contains("async def import_("), "{code}");

    Ok(())
}
