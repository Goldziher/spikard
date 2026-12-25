#[path = "support/quality.rs"]
mod quality;

use openapiv3::OpenAPI;
use quality::QualityValidator;
use spikard_cli::codegen::{DtoConfig, PhpDtoStyle, PhpGenerator, TargetLanguage, generate_from_openapi};
use std::fs;
use std::path::Path;

#[test]
fn php_generator_emits_models_and_controller_skeletons() {
    let spec: OpenAPI = serde_json::from_value(serde_json::json!({
        "openapi": "3.0.3",
        "info": { "title": "Test API", "version": "1.0.0" },
        "components": {
            "schemas": {
                "User": {
                    "type": "object",
                    "description": "A user record",
                    "properties": {
                        "id": { "type": "string" },
                        "age": { "type": "integer" },
                        "tags": { "type": "array", "items": { "type": "string" } }
                    },
                    "required": ["id"]
                }
            }
        },
        "paths": {
            "/users": {
                "post": {
                    "requestBody": {
                        "content": {
                            "application/json": {
                                "schema": { "$ref": "#/components/schemas/User" }
                            }
                        }
                    },
                    "responses": {
                        "201": {
                            "description": "created",
                            "content": {
                                "application/json": {
                                    "schema": { "$ref": "#/components/schemas/User" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }))
    .expect("spec");

    let generator = PhpGenerator::new(spec, PhpDtoStyle::ReadonlyClass);
    let output = generator.generate().expect("generate");

    assert!(output.contains("declare(strict_types=1);"));
    assert!(output.contains("namespace SpikardGenerated;"));
    assert!(output.contains("readonly class User"));
    assert!(output.contains("public string $id"));
    assert!(output.contains("public ?int $age"));
    assert!(output.contains("array"));
    assert!(output.contains("class UsersController") || output.contains("Controller"));
}

#[test]
fn php_generator_has_valid_php_header() {
    let spec: OpenAPI = serde_json::from_value(serde_json::json!({
        "openapi": "3.1.0",
        "info": { "title": "My API", "version": "2.0.0" },
        "paths": {}
    }))
    .expect("spec");

    let generator = PhpGenerator::new(spec, PhpDtoStyle::ReadonlyClass);
    let output = generator.generate().expect("generate");

    assert!(output.starts_with("<?php"));
    assert!(output.contains("declare(strict_types=1);"));
    assert!(output.contains("namespace SpikardGenerated;"));
    assert!(output.contains("My API"));
    assert!(output.contains("3.1.0"));
}

#[test]
fn php_generator_handles_multiple_properties_in_model() {
    let spec: OpenAPI = serde_json::from_value(serde_json::json!({
        "openapi": "3.0.3",
        "info": { "title": "Test API", "version": "1.0.0" },
        "components": {
            "schemas": {
                "Product": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string" },
                        "name": { "type": "string" },
                        "price": { "type": "number" },
                        "inStock": { "type": "boolean" },
                        "quantity": { "type": "integer" }
                    },
                    "required": ["id", "name", "price"]
                }
            }
        },
        "paths": {}
    }))
    .expect("spec");

    let generator = PhpGenerator::new(spec, PhpDtoStyle::ReadonlyClass);
    let output = generator.generate().expect("generate");

    assert!(output.contains("readonly class Product"));
    assert!(output.contains("public string $id,"));
    assert!(output.contains("public string $name,"));
    assert!(output.contains("public float $price,"));
    assert!(output.contains("public ?bool $inStock = null"));
    assert!(output.contains("public ?int $quantity = null"));
}

#[test]
fn php_generator_handles_nullable_properties() {
    let spec: OpenAPI = serde_json::from_value(serde_json::json!({
        "openapi": "3.0.3",
        "info": { "title": "Test API", "version": "1.0.0" },
        "components": {
            "schemas": {
                "Post": {
                    "type": "object",
                    "properties": {
                        "title": { "type": "string" },
                        "description": { "type": "string" },
                        "author": { "type": "string" }
                    },
                    "required": ["title"]
                }
            }
        },
        "paths": {}
    }))
    .expect("spec");

    let generator = PhpGenerator::new(spec, PhpDtoStyle::ReadonlyClass);
    let output = generator.generate().expect("generate");

    assert!(output.contains("public string $title,"));
    assert!(output.contains("public ?string $description = null"));
    assert!(output.contains("public ?string $author = null"));
}

#[test]
fn php_generator_handles_empty_models() {
    let spec: OpenAPI = serde_json::from_value(serde_json::json!({
        "openapi": "3.0.3",
        "info": { "title": "Test API", "version": "1.0.0" },
        "components": {
            "schemas": {
                "Empty": {
                    "type": "object",
                    "properties": {},
                    "required": []
                }
            }
        },
        "paths": {}
    }))
    .expect("spec");

    let generator = PhpGenerator::new(spec, PhpDtoStyle::ReadonlyClass);
    let output = generator.generate().expect("generate");

    assert!(output.contains("readonly class Empty"));
    assert!(output.contains("// Empty schema"));
}

#[test]
fn php_generator_creates_controllers_from_paths() {
    let spec: OpenAPI = serde_json::from_value(serde_json::json!({
        "openapi": "3.0.3",
        "info": { "title": "Test API", "version": "1.0.0" },
        "paths": {
            "/products": {
                "get": {
                    "responses": {
                        "200": {
                            "description": "Success",
                            "content": { "application/json": { "schema": { "type": "array" } } }
                        }
                    }
                }
            },
            "/products/{id}": {
                "get": {
                    "parameters": [
                        {
                            "name": "id",
                            "in": "path",
                            "required": true,
                            "schema": { "type": "string" }
                        }
                    ],
                    "responses": {
                        "200": {
                            "description": "Success",
                            "content": { "application/json": { "schema": { "type": "object" } } }
                        }
                    }
                }
            }
        }
    }))
    .expect("spec");

    let generator = PhpGenerator::new(spec, PhpDtoStyle::ReadonlyClass);
    let output = generator.generate().expect("generate");

    assert!(output.contains("class ProductsController"));
    assert!(output.contains(r#"#[\Symfony\Component\Routing\Attribute\Route("/products""#));
    assert!(output.contains(r#"#[\Symfony\Component\Routing\Attribute\Route("/products/{id}""#));
}

#[test]
fn php_generator_promotes_inline_object_payloads_to_named_models() {
    let spec: OpenAPI = serde_json::from_value(serde_json::json!({
        "openapi": "3.1.0",
        "info": { "title": "Inline Shapes API", "version": "1.0.0" },
        "paths": {
            "/widgets": {
                "post": {
                    "operationId": "createWidget",
                    "requestBody": {
                        "required": true,
                        "content": {
                            "application/json": {
                                "schema": {
                                    "type": "object",
                                    "properties": {
                                        "name": { "type": "string" },
                                        "size": { "type": "integer" },
                                        "metadata": {
                                            "type": "object",
                                            "properties": {
                                                "enabled": { "type": "boolean" }
                                            },
                                            "required": ["enabled"]
                                        }
                                    },
                                    "required": ["name"]
                                }
                            }
                        }
                    },
                    "responses": {
                        "201": {
                            "description": "Created",
                            "content": {
                                "application/json": {
                                    "schema": {
                                        "type": "object",
                                        "properties": {
                                            "id": { "type": "string" },
                                            "status": { "type": "string" }
                                        },
                                        "required": ["id", "status"]
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }))
    .expect("spec");

    let generator = PhpGenerator::new(spec, PhpDtoStyle::ReadonlyClass);
    let output = generator.generate().expect("generate");

    assert!(
        output.contains("readonly class CreateWidgetRequestBody"),
        "inline request bodies should get named model classes"
    );
    assert!(
        output.contains("readonly class CreateWidgetRequestBodyMetadata"),
        "nested inline objects should also get named models"
    );
    assert!(
        output.contains("@param CreateWidgetRequestBody $body"),
        "controller docs should reference the generated request body model"
    );
    assert!(
        output.contains("public function createWidget(CreateWidgetRequestBody $body): CreateWidgetResponseBody"),
        "controller signature should use generated inline request and response models"
    );
    assert!(
        output.contains("readonly class CreateWidgetResponseBody"),
        "inline responses should get named model classes"
    );
}

#[test]
fn php_generator_promotes_component_nested_objects_without_duplicate_parent_aliases() {
    let schema_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/openapi_schemas/complex_nested.json");
    let spec: OpenAPI = serde_json::from_str(&fs::read_to_string(schema_path).expect("fixture")).expect("spec");

    let generator = PhpGenerator::new(spec, PhpDtoStyle::ReadonlyClass);
    let output = generator.generate().expect("generate");

    assert!(output.contains("readonly class OrganizationSettingsIntegrations"));
    assert!(output.contains("public ?OrganizationSettingsIntegrations $integrations = null"));
    assert!(!output.contains("readonly class OrganizationIntegrations"));
    assert!(!output.contains("readonly class OrganizationNotifications"));
}

#[test]
fn php_openapi_generated_code_validates() {
    let spec: OpenAPI = serde_json::from_value(serde_json::json!({
        "openapi": "3.1.0",
        "info": { "title": "Validation API", "version": "1.0.0" },
        "components": {
            "schemas": {
                "Widget": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string" },
                        "name": { "type": "string" }
                    },
                    "required": ["id", "name"]
                }
            }
        },
        "paths": {
            "/widgets": {
                "post": {
                    "operationId": "createWidget",
                    "requestBody": {
                        "required": true,
                        "content": {
                            "application/json": {
                                "schema": { "$ref": "#/components/schemas/Widget" }
                            }
                        }
                    },
                    "responses": {
                        "201": {
                            "description": "Created",
                            "content": {
                                "application/json": {
                                    "schema": { "$ref": "#/components/schemas/Widget" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }))
    .expect("spec");

    let generator = PhpGenerator::new(spec, PhpDtoStyle::ReadonlyClass);
    let output = generator.generate().expect("generate");
    let report = QualityValidator::new(TargetLanguage::Php)
        .validate_all(&output)
        .expect("php quality validation should run");

    assert!(
        report.is_valid(),
        "generated PHP OpenAPI code should validate cleanly: {report}"
    );
}

#[test]
fn php_openapi_auth_service_example_validates() {
    let schema_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/schemas/auth-service.openapi.yaml");
    let output = generate_from_openapi(&schema_path, TargetLanguage::Php, &DtoConfig::default())
        .expect("generate")
        .code;
    let report = QualityValidator::new(TargetLanguage::Php)
        .validate_all(&output)
        .expect("php quality validation should run");

    assert!(
        report.is_valid(),
        "generated PHP auth-service OpenAPI code should validate cleanly: {report}"
    );
    assert!(!output.contains("StringBackedEnum"));
}

#[test]
fn php_generator_handles_multiple_http_methods() {
    let spec: OpenAPI = serde_json::from_value(serde_json::json!({
        "openapi": "3.0.3",
        "info": { "title": "Test API", "version": "1.0.0" },
        "paths": {
            "/items": {
                "get": {
                    "operationId": "listItems",
                    "responses": { "200": { "description": "Success", "content": { "application/json": { "schema": { "type": "array" } } } } }
                },
                "post": {
                    "operationId": "createItem",
                    "responses": { "201": { "description": "Created", "content": { "application/json": { "schema": { "type": "object" } } } } }
                },
                "put": {
                    "operationId": "updateItem",
                    "responses": { "200": { "description": "Success", "content": { "application/json": { "schema": { "type": "object" } } } } }
                },
                "delete": {
                    "operationId": "deleteItem",
                    "responses": { "204": { "description": "Deleted" } }
                }
            }
        }
    }))
    .expect("spec");

    let generator = PhpGenerator::new(spec, PhpDtoStyle::ReadonlyClass);
    let output = generator.generate().expect("generate");

    assert!(output.contains("public function listItems"));
    assert!(output.contains("public function createItem"));
    assert!(output.contains("public function updateItem"));
    assert!(output.contains("public function deleteItem"));
    assert!(output.contains("methods: ['GET']"));
    assert!(output.contains("methods: ['POST']"));
    assert!(output.contains("methods: ['PUT']"));
    assert!(output.contains("methods: ['DELETE']"));
}

#[test]
fn php_generator_handles_path_and_query_parameters() {
    let spec: OpenAPI = serde_json::from_value(serde_json::json!({
        "openapi": "3.0.3",
        "info": { "title": "Test API", "version": "1.0.0" },
        "paths": {
            "/users/{userId}/posts/{postId}": {
                "get": {
                    "operationId": "getPost",
                    "parameters": [
                        {
                            "name": "userId",
                            "in": "path",
                            "required": true,
                            "schema": { "type": "string" }
                        },
                        {
                            "name": "postId",
                            "in": "path",
                            "required": true,
                            "schema": { "type": "string" }
                        },
                        {
                            "name": "includeComments",
                            "in": "query",
                            "required": false,
                            "schema": { "type": "string" }
                        }
                    ],
                    "responses": {
                        "200": {
                            "description": "Success",
                            "content": { "application/json": { "schema": { "type": "object" } } }
                        }
                    }
                }
            }
        }
    }))
    .expect("spec");

    let generator = PhpGenerator::new(spec, PhpDtoStyle::ReadonlyClass);
    let output = generator.generate().expect("generate");

    assert!(
        output.contains("public function getPost(string $userId, string $postId, ?string $includeComments = null)")
    );
}

#[test]
fn php_generator_preserves_parameter_types_and_orders_required_params_before_optional_ones() {
    let spec: OpenAPI = serde_json::from_value(serde_json::json!({
        "openapi": "3.1.0",
        "info": { "title": "Typed Params API", "version": "1.0.0" },
        "components": {
            "schemas": {
                "CreateTaskInput": {
                    "type": "object",
                    "properties": {
                        "title": { "type": "string" },
                        "priority": { "type": "string", "enum": ["low", "high"] }
                    },
                    "required": ["title", "priority"]
                }
            }
        },
        "paths": {
            "/projects/{projectId}/tasks": {
                "post": {
                    "operationId": "createTask",
                    "parameters": [
                        {
                            "name": "projectId",
                            "in": "path",
                            "required": true,
                            "schema": { "type": "integer" }
                        },
                        {
                            "name": "limit",
                            "in": "query",
                            "required": true,
                            "schema": { "type": "integer" }
                        },
                        {
                            "name": "dryRun",
                            "in": "query",
                            "required": false,
                            "schema": { "type": "boolean" }
                        }
                    ],
                    "requestBody": {
                        "required": true,
                        "content": {
                            "application/json": {
                                "schema": { "$ref": "#/components/schemas/CreateTaskInput" }
                            }
                        }
                    },
                    "responses": {
                        "201": {
                            "description": "Created",
                            "content": {
                                "application/json": {
                                    "schema": { "$ref": "#/components/schemas/CreateTaskInput" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }))
    .expect("spec");

    let generator = PhpGenerator::new(spec, PhpDtoStyle::ReadonlyClass);
    let output = generator.generate().expect("generate");

    assert!(output.contains("enum CreateTaskInputPriority: string"));
    assert!(output.contains("public CreateTaskInputPriority $priority"));
    assert!(output.contains("@param CreateTaskInputPriority $priority"));
    assert!(output.contains("@param int $projectId"));
    assert!(output.contains("@param int $limit"));
    assert!(output.contains("@param bool|null $dryRun"));
    assert!(output.contains(
        "public function createTask(int $projectId, int $limit, CreateTaskInput $body, ?bool $dryRun = null)"
    ));
}

#[test]
fn php_generator_uses_semantic_types_for_string_formats_and_enums() {
    let spec: OpenAPI = serde_json::from_value(serde_json::json!({
        "openapi": "3.1.0",
        "info": { "title": "Event API", "version": "1.0.0" },
        "components": {
            "schemas": {
                "Event": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string", "format": "uuid" },
                        "startsAt": { "type": "string", "format": "date-time" },
                        "eventDate": { "type": "string", "format": "date" },
                        "status": { "type": "string", "enum": ["scheduled", "cancelled"] }
                    },
                    "required": ["id", "startsAt", "eventDate", "status"]
                }
            }
        },
        "paths": {
            "/events/{eventId}": {
                "get": {
                    "operationId": "getEvent",
                    "parameters": [
                        {
                            "name": "eventId",
                            "in": "path",
                            "required": true,
                            "schema": { "type": "string", "format": "uuid" }
                        },
                        {
                            "name": "status",
                            "in": "query",
                            "required": false,
                            "schema": { "type": "string", "enum": ["scheduled", "cancelled"] }
                        }
                    ],
                    "responses": {
                        "200": {
                            "description": "Success",
                            "content": {
                                "application/json": {
                                    "schema": { "$ref": "#/components/schemas/Event" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }))
    .expect("spec");

    let generator = PhpGenerator::new(spec, PhpDtoStyle::ReadonlyClass);
    let output = generator.generate().expect("generate");

    assert!(output.contains("readonly class UuidValue"));
    assert!(output.contains("enum EventStatus: string"));
    assert!(output.contains("case Scheduled = \"scheduled\";"));
    assert!(output.contains("case Cancelled = \"cancelled\";"));
    assert!(output.contains("public UuidValue $id"));
    assert!(output.contains("public \\DateTimeImmutable $startsAt"));
    assert!(output.contains("public \\DateTimeImmutable $eventDate"));
    assert!(output.contains("public EventStatus $status"));
    assert!(output.contains("enum GetEventStatus: string"));
    assert!(output.contains("@param UuidValue $eventId"));
    assert!(output.contains("@param GetEventStatus|null $status"));
    assert!(output.contains("public function getEvent(UuidValue $eventId, ?GetEventStatus $status = null): Event"));
}

#[test]
fn php_generator_escapes_special_characters_in_strings() {
    let spec: OpenAPI = serde_json::from_value(serde_json::json!({
        "openapi": "3.0.3",
        "info": {
            "title": "API with 'quotes' and \"special\" chars",
            "version": "1.0.0"
        },
        "components": {
            "schemas": {
                "Test": {
                    "type": "object",
                    "description": "Test with\nnewlines\tand\rcarriage",
                    "properties": {
                        "field": { "type": "string" }
                    }
                }
            }
        },
        "paths": {}
    }))
    .expect("spec");

    let generator = PhpGenerator::new(spec, PhpDtoStyle::ReadonlyClass);
    let output = generator.generate().expect("generate");

    assert!(output.contains("Test with") || output.contains("quotes") || output.contains("special"));
}

#[test]
fn php_generator_handles_reference_types() {
    let spec: OpenAPI = serde_json::from_value(serde_json::json!({
        "openapi": "3.0.3",
        "info": { "title": "Test API", "version": "1.0.0" },
        "components": {
            "schemas": {
                "Address": {
                    "type": "object",
                    "properties": {
                        "street": { "type": "string" },
                        "city": { "type": "string" }
                    },
                    "required": ["street", "city"]
                },
                "User": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string" },
                        "address": { "$ref": "#/components/schemas/Address" }
                    },
                    "required": ["name", "address"]
                }
            }
        },
        "paths": {}
    }))
    .expect("spec");

    let generator = PhpGenerator::new(spec, PhpDtoStyle::ReadonlyClass);
    let output = generator.generate().expect("generate");

    assert!(output.contains("readonly class Address"));
    assert!(output.contains("readonly class User"));
}

#[test]
fn php_generator_includes_phpdoc_comments() {
    let spec: OpenAPI = serde_json::from_value(serde_json::json!({
        "openapi": "3.0.3",
        "info": { "title": "Test API", "version": "1.0.0" },
        "paths": {
            "/test": {
                "get": {
                    "summary": "Test endpoint",
                    "description": "This endpoint tests something important",
                    "responses": {
                        "200": {
                            "description": "Success",
                            "content": { "application/json": { "schema": { "type": "object" } } }
                        }
                    }
                }
            }
        }
    }))
    .expect("spec");

    let generator = PhpGenerator::new(spec, PhpDtoStyle::ReadonlyClass);
    let output = generator.generate().expect("generate");

    assert!(output.contains("/**"));
    assert!(output.contains("Test endpoint"));
    assert!(output.contains("This endpoint tests something important"));
    assert!(output.contains("@return array"));
}

#[test]
fn php_generator_orders_controllers_by_name_and_escapes_spec_text() {
    let names = [
        "users", "admins", "teams", "orders", "invoices", "files", "zones", "books",
    ];
    let paths: serde_json::Map<_, _> = names
        .iter()
        .map(|name| {
            (
                format!("/{name}/it's"),
                serde_json::json!({"get": {
                    "summary": "Match */ everything",
                    "responses": {"204": {"description": "done"}}
                }}),
            )
        })
        .collect();
    let spec: OpenAPI = serde_json::from_value(serde_json::json!({
        "openapi": "3.0.3",
        "info": {"title": "Order", "version": "1.0.0"},
        "paths": paths
    }))
    .expect("spec");
    let output = PhpGenerator::new(spec, PhpDtoStyle::ReadonlyClass)
        .generate()
        .expect("generate");

    let controllers: Vec<_> = output
        .lines()
        .filter(|line| line.starts_with("class ") && line.ends_with("Controller"))
        .collect();
    assert_eq!(controllers.len(), names.len());
    assert!(controllers.is_sorted(), "{controllers:?}");
    assert!(
        output.contains(r#"#[\Symfony\Component\Routing\Attribute\Route("/users/it's", methods: ['GET'])]"#),
        "{output}"
    );
    assert!(output.contains("     * Match *\\/ everything\n"), "{output}");
}

fn generator(components: &serde_json::Value, paths: &serde_json::Value) -> PhpGenerator {
    let spec: OpenAPI = serde_json::from_value(serde_json::json!({
        "openapi": "3.0.3",
        "info": { "title": "Test API", "version": "1.0.0" },
        "components": components,
        "paths": paths
    }))
    .expect("spec");
    PhpGenerator::new(spec, PhpDtoStyle::ReadonlyClass)
}

/// The code of a document with only schemas. PHP has to accept it.
fn models(schemas: &serde_json::Value) -> String {
    let components = serde_json::json!({ "schemas": schemas });
    loadable(&generator(&components, &serde_json::json!({})))
}

fn loadable(generator: &PhpGenerator) -> String {
    let code = generator.generate().expect("generate");
    QualityValidator::new(TargetLanguage::Php)
        .validate_syntax(&code)
        .unwrap_or_else(|error| panic!("{error}\n{code}"));
    code
}

fn reported(generator: &PhpGenerator) -> Vec<String> {
    generator.unsupported().iter().map(ToString::to_string).collect()
}

fn assert_has(code: &str, expected: &[&str]) {
    for text in expected {
        assert!(code.contains(text), "no {text:?} in:\n{code}");
    }
}

/// What PHP prints for `script` in the namespace of the generated code.
fn run_php(code: &str, script: &str) -> String {
    let directory = tempfile::tempdir().expect("temp dir");
    std::fs::write(directory.path().join("Generated.php"), code).expect("write code");
    std::fs::write(
        directory.path().join("main.php"),
        format!("<?php\nnamespace SpikardGenerated;\nrequire __DIR__ . '/Generated.php';\n{script}\n"),
    )
    .expect("write script");
    let output = std::process::Command::new("php")
        .arg(directory.path().join("main.php"))
        .output()
        .expect("php should run");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        output.status.success(),
        "{stdout}\n{}\n{code}",
        String::from_utf8_lossy(&output.stderr)
    );
    stdout
}

#[test]
fn recursive_schemas_end() {
    let code = models(&serde_json::json!({
        "Category": {
            "type": "object",
            "required": ["name"],
            "properties": {
                "name": { "type": "string" },
                "parent": { "$ref": "#/components/schemas/Category" },
                "children": { "type": "array", "items": { "$ref": "#/components/schemas/Category" } }
            }
        },
        "Tree": { "type": "array", "items": { "$ref": "#/components/schemas/Tree" } },
        "Forest": {
            "type": "array",
            "items": { "type": "object", "properties": { "trees": { "$ref": "#/components/schemas/Forest" } } }
        },
        "Loop": { "allOf": [{ "$ref": "#/components/schemas/Loop" }, { "type": "object", "properties": { "id": { "type": "integer" } } }] },
        "Holder": { "type": "object", "properties": { "tree": { "$ref": "#/components/schemas/Tree" } } },
        "Chain": { "allOf": [{ "type": "object", "properties": { "child": { "allOf": [
            { "$ref": "#/components/schemas/Chain" },
            { "type": "object", "properties": { "label": { "type": "string" } } }
        ] } } }] }
    }));
    assert_has(
        &code,
        &[
            "public ?Category $parent = null",
            "@param list<Category>|null $children",
            "@param list<mixed>|null $tree",
            "@param list<ForestItem>|null $trees",
            "readonly class Loop\n",
            "public ?int $id = null",
            "readonly class Chain\n",
            "readonly class ChainChild\n",
            "public ?ChainChild $child = null",
            "public ?string $label = null",
        ],
    );
    assert!(!code.contains("class ChainChildChild"), "{code}");
}

#[test]
fn an_inherited_property_keeps_the_type_of_its_owner() {
    let code = models(&serde_json::json!({
        "Base": { "allOf": [
            { "type": "object", "properties": { "status": { "type": "string", "enum": ["on", "off"] } } }
        ] },
        "Derived": { "allOf": [
            { "$ref": "#/components/schemas/Base" },
            { "type": "object", "properties": { "id": { "type": "integer" } } }
        ] }
    }));
    assert_eq!(code.matches("enum BaseStatus: string").count(), 1, "{code}");
    assert_eq!(code.matches("public ?BaseStatus $status = null").count(), 2, "{code}");
    assert!(!code.contains("DerivedStatus"), "{code}");
}

#[test]
fn an_untyped_value_is_never_declared_as_nullable_mixed() {
    let any = serde_json::json!({ "oneOf": [{ "type": "string" }, { "type": "integer" }], "nullable": true });
    let generator = generator(
        &serde_json::json!({ "schemas": {
            "Setting": { "type": "object", "properties": { "value": any, "extra": {} } }
        } }),
        &serde_json::json!({ "/settings": { "get": {
            "operationId": "findSettings",
            "parameters": [{ "name": "value", "in": "query", "schema": any }],
            "responses": { "204": { "description": "Nothing" } }
        } } }),
    );
    let code = loadable(&generator);
    assert_has(
        &code,
        &[
            "public mixed $value = null",
            "public mixed $extra = null",
            "@param mixed $value",
            "function findSettings(mixed $value = null)",
        ],
    );
    assert!(!code.contains("?mixed") && !code.contains("mixed|null"), "{code}");
}

#[test]
fn a_nullable_schema_accepts_null() {
    let code = models(&serde_json::json!({
        "Nickname": { "type": "string", "nullable": true },
        "Address": { "type": "object", "nullable": true, "properties": { "city": { "type": "string" } } },
        "User": {
            "type": "object",
            "required": ["name", "nickname", "address", "size", "email", "tags"],
            "properties": {
                "name": { "type": "string" },
                "nickname": { "$ref": "#/components/schemas/Nickname" },
                "address": { "$ref": "#/components/schemas/Address" },
                "size": { "type": "string", "enum": ["s", "m", null] },
                "email": { "type": "string", "nullable": true },
                "tags": { "type": "array", "items": { "$ref": "#/components/schemas/Nickname" } }
            }
        }
    }));
    assert_has(
        &code,
        &[
            "public string $name,",
            "public ?string $nickname,",
            "public ?Address $address,",
            "public ?UserSize $size,",
            "public ?string $email,",
            "@param string|null $email",
            "@param list<string|null> $tags",
        ],
    );
    assert_eq!(
        run_php(
            &code,
            "$user = new User(name: 'Ada', nickname: null, address: null, size: null, email: null, tags: [null]); echo json_encode($user->email);"
        ),
        "null"
    );
}

#[test]
fn a_component_that_is_not_an_object_becomes_its_type() {
    let generator = generator(
        &serde_json::json!({ "schemas": {
            "Id": { "type": "string", "format": "uuid" },
            "Names": { "type": "array", "items": { "type": "string" } },
            "Prices": { "type": "object", "additionalProperties": { "type": "number" } },
            "Alias": { "$ref": "#/components/schemas/Id" },
            "Base": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "$ref": "#/components/schemas/Alias" },
                    "origin": { "type": "object", "properties": { "host": { "type": "string" } } }
                }
            },
            "Item": {
                "allOf": [
                    { "$ref": "#/components/schemas/Base" },
                    {
                        "type": "object",
                        "required": ["names"],
                        "properties": {
                            "names": { "$ref": "#/components/schemas/Names" },
                            "prices": { "$ref": "#/components/schemas/Prices" },
                            "described": { "allOf": [{ "$ref": "#/components/schemas/Base" }, { "description": "Again" }] }
                        }
                    }
                ]
            }
        } }),
        &serde_json::json!({ "/list": { "get": {
            "operationId": "listNames",
            "responses": { "200": {
                "description": "Names",
                "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Names" } } }
            } }
        } } }),
    );
    let code = loadable(&generator);
    assert_has(
        &code,
        &[
            "readonly class Item\n",
            "public UuidValue $id,",
            "public array $names,",
            "@param list<string> $names",
            "@param array<string, float>|null $prices",
            "public ?BaseOrigin $origin = null",
            "public ?Base $described = null",
            "@return list<string>",
            "function listNames(): array",
        ],
    );
    for class in [
        "class Id",
        "class Names",
        "class Prices",
        "class Alias",
        "ItemOrigin",
        "Unsupported",
    ] {
        assert!(!code.contains(class), "{class} in:\n{code}");
    }
    assert!(reported(&generator).is_empty());
}

#[test]
fn the_parts_of_a_schema_that_a_class_cannot_carry_are_reported() {
    let generator = generator(
        &serde_json::json!({ "schemas": {
            "Mixture": { "allOf": [{ "type": "string" }, { "type": "object", "properties": {} }] },
            "Open": {
                "type": "object",
                "properties": { "id": { "type": "integer" } },
                "additionalProperties": { "type": "string" }
            },
            "Choice": {
                "type": "object",
                "properties": { "id": { "type": "integer" } },
                "oneOf": [{ "required": ["id"] }, { "required": ["name"] }]
            },
            "Twice": { "allOf": [
                { "type": "object", "properties": { "id": { "type": "integer" } } },
                { "type": "object", "properties": { "id": { "type": "string" } } }
            ] },
            "Status": { "type": "string", "enum": ["on", "off"] },
            "Level": { "type": "string", "enum": ["low", "high"], "not": { "enum": ["low"] } },
            "Codes": {
                "type": "array",
                "items": { "type": "string" },
                "allOf": [{ "maxItems": 3 }],
                "anyOf": [{ "minItems": 1 }, { "minItems": 2 }]
            },
            "Holder": {
                "type": "object",
                "properties": {
                    "mixture": { "$ref": "#/components/schemas/Mixture" },
                    "part": { "$ref": "#/components/schemas/Open/properties/id" },
                    "status": { "type": "string", "allOf": [{ "$ref": "#/components/schemas/Status" }] },
                    "size": { "type": "integer", "oneOf": [{ "minimum": 1 }, { "maximum": -1 }] },
                    "note": { "type": "string", "allOf": [{ "description": "Only a text" }] }
                }
            }
        } }),
        &serde_json::json!({}),
    );
    let code = loadable(&generator);
    assert_has(
        &code,
        &[
            "public mixed $mixture = null",
            "public mixed $part = null",
            "public ?string $id = null",
        ],
    );
    let reported = reported(&generator);
    for pointer in [
        "#/components/schemas/Mixture/allOf: ",
        "#/components/schemas/Open/additionalProperties: ",
        "#/components/schemas/Choice/oneOf: ",
        "#/components/schemas/Twice/allOf/1/properties/id: ",
        "#/components/schemas/Holder/properties/part: ",
        "#/components/schemas/Level/not: ",
        "#/components/schemas/Codes/allOf: ",
        "#/components/schemas/Codes/anyOf: ",
        "#/components/schemas/Holder/properties/status/allOf: ",
        "#/components/schemas/Holder/properties/size/oneOf: ",
    ] {
        assert_eq!(
            reported.iter().filter(|text| text.starts_with(pointer)).count(),
            1,
            "{pointer} in {reported:#?}"
        );
    }
    assert_eq!(reported.len(), 10, "{reported:#?}");
}

#[test]
fn every_parameter_of_an_operation_reaches_the_handler() {
    let generator = generator(
        &serde_json::json!({
            "parameters": {
                "Page": { "name": "page", "in": "query", "required": true, "schema": { "type": "integer" } },
                "Trace": { "$ref": "#/components/parameters/RequestId" },
                "RequestId": { "name": "X-Request-ID", "in": "header", "required": true, "schema": { "type": "string" } }
            },
            "requestBodies": { "Note": { "required": true, "content": { "application/json": { "schema": {
                "type": "object", "properties": { "text": { "type": "string" } }
            } } } } },
            "responses": { "Note": { "description": "A note", "content": { "application/json; charset=utf-8": { "schema": {
                "type": "object", "properties": { "id": { "type": "integer" } }
            } } } } }
        }),
        &serde_json::json!({ "/notes/{id}": {
            "parameters": [
                { "name": "limit", "in": "query", "schema": { "type": "string" } },
                { "name": "id", "in": "path", "required": true, "schema": { "type": "integer" } },
                { "$ref": "#/components/parameters/Trace" }
            ],
            "put": {
                "operationId": "putNote",
                "parameters": [
                    { "$ref": "#/components/parameters/Page" },
                    { "name": "limit", "in": "query", "schema": { "type": "integer" } },
                    { "name": "session", "in": "cookie", "schema": { "type": "string" } },
                    { "$ref": "#/components/parameters/Missing" },
                    { "name": "raw", "in": "query", "content": { "text/plain": { "schema": { "type": "string" } } } }
                ],
                "requestBody": { "$ref": "#/components/requestBodies/Note" },
                "responses": { "202": { "$ref": "#/components/responses/Note" } }
            }
        } }),
    );
    let code = loadable(&generator);
    assert_has(
        &code,
        &[
            "public function putNote(int $id, string $xRequestId, int $page, PutNoteRequestBody $body, \
             ?int $limit = null, ?string $session = null, mixed $raw = null): PutNoteResponseBody",
            "@param string $xRequestId header X-Request-ID",
            "@param string|null $session cookie session",
        ],
    );
    let reported = reported(&generator);
    assert_eq!(reported.len(), 2, "{reported:#?}");
    assert!(
        reported[0].starts_with("#/paths/~1notes~1{id}/put/parameters/3: "),
        "{reported:#?}"
    );
    assert!(
        reported[1].starts_with("#/paths/~1notes~1{id}/put/parameters/4/content: "),
        "{reported:#?}"
    );
}

/// `SpikardGenerated\Route` would be the model, and without the model a class that does not exist.
#[test]
fn a_route_attribute_names_the_class_of_symfony() {
    let code = generator(
        &serde_json::json!({ "schemas": { "Route": { "type": "object", "properties": { "id": { "type": "integer" } } } } }),
        &serde_json::json!({ "/routes": { "get": {
            "operationId": "listRoutes",
            "responses": { "204": { "description": "Nothing" } }
        } } }),
    )
    .generate()
    .expect("generate");
    let stub = "namespace Symfony\\Component\\Routing\\Attribute;\n\
                #[\\Attribute(\\Attribute::TARGET_METHOD)]\n\
                final class Route { public function __construct(public string $path, public array $methods = []) {} }\n";
    let code = format!("{code}\n{stub}");
    let printed = run_php(
        &code,
        "$method = new \\ReflectionMethod(RoutesController::class, 'listRoutes');\n\
         $route = $method->getAttributes()[0]->newInstance();\n\
         echo $route->path, ' ', implode(',', $route->methods);",
    );
    assert_eq!(printed, "/routes GET");
}

#[test]
fn names_that_become_equal_stay_apart() {
    let list = |values: &[&str]| {
        serde_json::json!({ "get": {
            "parameters": [
                { "name": "sort", "in": "query", "schema": { "type": "string", "enum": values } },
                { "name": "body", "in": "query", "schema": { "type": "string" } }
            ],
            "requestBody": { "required": true, "content": { "application/json": { "schema": { "type": "array" } } } },
            "responses": { "204": { "description": "Nothing" } }
        } })
    };
    let code = loadable(&generator(
        &serde_json::json!({ "schemas": {
            "User-name": { "type": "object", "properties": {
                "first-name": { "type": "string" },
                "firstName": { "type": "string" }
            } },
            "UserName": { "type": "string", "enum": ["asc", "ASC", "a-b", "a_b"] },
            "UuidValue": { "type": "object", "properties": { "id": { "type": "string", "format": "uuid" } } }
        } }),
        &serde_json::json!({
            "/teams": list(&["size"]),
            "/users/id": { "get": { "responses": { "204": { "description": "Nothing" } } } },
            "/users/{id}": list(&["name", "age"])
        }),
    ));
    assert_has(
        &code,
        &[
            "enum GetUsersIdSort: string\n{\n    case Name = \"name\";\n    case Age = \"age\";\n}",
            "enum GetTeamsSort: string\n{\n    case Size = \"size\";\n}",
            "getUsersId2(array $body, ?GetUsersIdSort $sort = null, ?string $body2 = null)",
            "getTeams(array $body, ?GetTeamsSort $sort = null, ?string $body2 = null)",
            "function getUsersId()",
            "readonly class UserName\n",
            "enum UserName2: string",
            "public ?string $firstName = null",
            "public ?string $firstName2 = null",
            "@param string|null $firstName JSON property first-name",
            "case Asc2 = \"ASC\";",
            "case AB2 = \"a_b\";",
            "readonly class UuidValue2\n",
        ],
    );
}

#[test]
fn a_uuid_that_only_a_response_has_brings_its_class() {
    let code = loadable(&generator(
        &serde_json::json!({}),
        &serde_json::json!({ "/token": { "get": {
            "operationId": "getToken",
            "responses": { "200": {
                "description": "A token",
                "content": { "application/json": { "schema": { "type": "string", "format": "uuid" } } }
            } }
        } } }),
    ));
    assert_has(&code, &["function getToken(): UuidValue", "readonly class UuidValue\n"]);
}

#[test]
fn the_generated_files_have_the_names_that_they_refer_to() {
    let project = generator(
        &serde_json::json!({ "schemas": { "Notes-Handler": { "type": "object" }, "NotesController": { "type": "object" } } }),
        &serde_json::json!({ "/notes": { "get": {
            "operationId": "listNotes",
            "responses": { "200": { "description": "Notes", "content": { "application/json": { "schema": {
                "type": "array", "items": { "$ref": "#/components/schemas/Notes-Handler" }
            } } } } }
        } } }),
    )
    .project()
    .expect("project");
    let directory = tempfile::tempdir().expect("temp dir");
    for file in &project {
        std::fs::write(directory.path().join(format!("{}.php", file.name)), &file.code).expect("write file");
    }
    QualityValidator::new(TargetLanguage::Php)
        .check_project(directory.path())
        .unwrap_or_else(|error| panic!("{error}: {project:#?}"));
}

/// `generate openapi` prints what the generator reports.
#[test]
fn the_command_reports_what_the_php_code_leaves_out() {
    let directory = tempfile::tempdir().expect("temp dir");
    let path = directory.path().join("openapi.json");
    let document = serde_json::json!({
        "openapi": "3.0.3",
        "info": { "title": "Open", "version": "1.0.0" },
        "paths": {},
        "components": { "schemas": { "Open": {
            "type": "object",
            "properties": { "id": { "type": "integer" } },
            "additionalProperties": { "type": "string" }
        } } }
    });
    fs::write(&path, document.to_string()).expect("write schema");
    let generated = generate_from_openapi(&path, TargetLanguage::Php, &DtoConfig::default()).expect("generate");
    assert!(
        generated
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.pointer == "/components/schemas/Open/additionalProperties"),
        "{:#?}",
        generated.diagnostics
    );
}
