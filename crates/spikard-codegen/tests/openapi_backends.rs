//! The source code each back end generates.
//!
//! The snapshots are in `tests/fixtures/backends`, `tests/fixtures/backend_projects` and
//! `tests/fixtures/security_projects`. After an intended change, rewrite them with
//! `SPIKARD_UPDATE_SNAPSHOTS=1 cargo test -p spikard-codegen --test openapi_backends` and review the
//! diff. The `corpus_*` documents have no snapshot: `escape_corpus` parses the code for them.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use spikard_codegen::backend::{Backend, Generated, Owner, Project, PythonModels};
use spikard_codegen::error::CodegenError;
use spikard_codegen::frontend::openapi;

const UPDATE_VARIABLE: &str = "SPIKARD_UPDATE_SNAPSHOTS";
const SPECS: [&str; 8] = [
    "complex_nested.json",
    "constructs_3_0.yaml",
    "constructs_3_1.yaml",
    "petstore_simple.json",
    "reference_3_1.yaml",
    "security_3_1.yaml",
    "unions_3_1.yaml",
    "user_crud.yaml",
];

/// The name of the back end in the snapshots.
const fn label(backend: Backend) -> &'static str {
    match backend {
        Backend::Rust => "rust",
        Backend::Python(PythonModels::Dataclass) => "python_dataclass",
        Backend::Python(PythonModels::Msgspec) => "python_msgspec",
        Backend::TypeScript => "typescript",
        Backend::Ruby => "ruby",
    }
}

fn package_file(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

fn read(path: &Path) -> String {
    fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
        .replace("\r\n", "\n")
}

fn generate(backend: Backend, document: &str) -> Generated {
    let parsed = openapi::parse(document).expect("a valid document");
    backend
        .generate(parsed)
        .unwrap_or_else(|error| panic!("{}: {error}", label(backend)))
}

/// The messages of the diagnostics.
fn messages(generated: &Generated) -> Vec<&str> {
    generated
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.message.as_str())
        .collect()
}

/// A document with these paths and component schemas.
fn document(paths: &Value, schemas: &Value) -> String {
    json!({
        "openapi": "3.1.0",
        "info": { "title": "Test", "version": "1" },
        "paths": paths,
        "components": { "schemas": schemas }
    })
    .to_string()
}

/// Compare `actual` with the snapshots in `directory`, which has to hold nothing else.
fn assert_snapshots(directory: &str, actual: &BTreeMap<String, String>) {
    let directory = package_file(directory);
    let mut stale = Vec::new();
    for (name, actual) in actual {
        let path = directory.join(name);
        if std::env::var_os(UPDATE_VARIABLE).is_some() {
            fs::create_dir_all(&directory).expect("create the directory of the snapshots");
            fs::write(&path, actual).expect("write snapshot");
        } else if !path.exists() {
            stale.push(format!("{name}: no snapshot"));
        } else if read(&path) != *actual {
            let expected = read(&path);
            let line = expected
                .lines()
                .zip(actual.lines())
                .position(|(expected, found)| expected != found);
            stale.push(format!("{name}: differs from line {:?}", line.map(|line| line + 1)));
        }
    }
    assert!(stale.is_empty(), "stale snapshots:\n{}", stale.join("\n"));
    let files: BTreeSet<String> = fs::read_dir(directory)
        .expect("the snapshots")
        .map(|entry| entry.expect("an entry").file_name().into_string().expect("UTF-8"))
        .collect();
    assert_eq!(files, actual.keys().cloned().collect());
}

#[test]
fn every_spec_matches_its_snapshot() {
    let mut actual = BTreeMap::new();
    for backend in Backend::ALL {
        for spec in SPECS {
            let source = read(&package_file(&format!("../../testing_data/openapi_schemas/{spec}")));
            let name = format!("{}.{spec}.txt", label(backend));
            actual.insert(name, generate(backend, &source).code);
        }
    }
    assert_snapshots("tests/fixtures/backends", &actual);
}

fn project(backend: Backend, document: &str) -> Project {
    let parsed = openapi::parse(document).expect("a valid document");
    backend
        .project(parsed)
        .unwrap_or_else(|error| panic!("{}: {error}", label(backend)))
}

/// Compare the project of every back end for `spec` with the snapshots in `directory`.
fn assert_project_snapshots(spec: &str, directory: &str) {
    let source = read(&package_file(&format!("../../testing_data/openapi_schemas/{spec}")));
    let mut actual = BTreeMap::new();
    for backend in Backend::ALL {
        for file in project(backend, &source).files {
            let name = format!("{}.{}.{}.txt", label(backend), file.name, file.extension);
            assert_eq!(actual.insert(name.clone(), file.code), None, "{name} is written twice");
        }
    }
    assert_snapshots(directory, &actual);
}

#[test]
fn every_project_matches_its_snapshot() {
    assert_project_snapshots("reference_3_1.yaml", "tests/fixtures/backend_projects");
}

/// The tests of the Python, Ruby and Node packages start these projects and send requests to them.
#[test]
fn every_secured_project_matches_its_snapshot() {
    assert_project_snapshots("security_3_1.yaml", "tests/fixtures/security_projects");
}

/// The handlers are the only file of the user. The generated files name an operation that was added,
/// so the type check, or in Ruby the start of the application, fails until the user has a handler.
#[test]
fn an_added_operation_is_required_by_the_generated_interface() {
    let operation = |id: &str| json!({ "operationId": id, "responses": { "204": { "description": "Done" } } });
    let before = document(&json!({ "/notes": { "get": operation("listNotes") } }), &json!({}));
    let after = document(
        &json!({ "/notes": { "get": operation("listNotes"), "post": operation("addNote") } }),
        &json!({}),
    );
    for (backend, member) in [
        (
            Backend::Rust,
            "fn add_note(&self, context: RequestContext) -> impl Future<Output = HandlerResult> + Send;",
        ),
        (
            Backend::Python(PythonModels::Dataclass),
            "    @abstractmethod\n    async def add_note(self) -> None:",
        ),
        (
            Backend::Python(PythonModels::Msgspec),
            "    @abstractmethod\n    async def add_note(self) -> None:",
        ),
        (
            Backend::TypeScript,
            "  addNote(request: TypedRequest): Promise<TypedResponse>;",
        ),
        (Backend::Ruby, "OPERATIONS = [:list_notes, :add_note].freeze"),
    ] {
        let files = |source: &str| {
            let (user, generated): (Vec<_>, Vec<_>) = project(backend, source)
                .files
                .into_iter()
                .partition(|file| file.owner == Owner::User);
            assert_eq!(user.len(), 1, "{backend:?}");
            assert_eq!(user[0].name, "handlers");
            generated
                .into_iter()
                .map(|file| file.code)
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert!(!files(&before).contains(member), "{backend:?}");
        let generated = files(&after);
        assert!(generated.contains(member), "`{member}` is not in\n{generated}");
    }
}

#[test]
fn a_name_in_the_document_does_not_hide_a_name_of_the_generated_code() {
    let source = document(
        &json!({ "/{self}": { "get": {
            "operationId": "api_handlers",
            "parameters": [
                { "name": "self", "in": "path", "required": true, "schema": { "type": "string" } },
                { "name": "api_handlers", "in": "query", "required": true, "schema": { "type": "string" } }
            ],
            "responses": { "204": { "description": "Done" } }
        } } }),
        &json!({}),
    );
    let python = project(Backend::Python(PythonModels::Dataclass), &source);
    let routes = python
        .files
        .iter()
        .find(|file| file.name == "routes")
        .expect("the routes");
    assert!(!routes.code.contains("def api_handlers("), "{}", routes.code);
    assert!(!routes.code.contains("        self: "), "{}", routes.code);
    assert_eq!(python.diagnostics.len(), 1, "the query parameter cannot be renamed");
}

#[test]
fn output_does_not_depend_on_the_run() {
    let source = read(&package_file("../../testing_data/openapi_schemas/reference_3_1.yaml"));
    for backend in Backend::ALL {
        assert_eq!(generate(backend, &source), generate(backend, &source), "{backend:?}");
    }
}

#[test]
fn an_empty_document_has_an_application_without_routes() {
    let source = document(&json!({}), &json!({}));
    for (backend, application) in [
        (Backend::Rust, "let app = App::new();"),
        (Backend::Python(PythonModels::Dataclass), "app = App()"),
        (Backend::TypeScript, "const app = new App();"),
        (Backend::Ruby, "APP = Spikard::App.new"),
    ] {
        let generated = generate(backend, &source);
        assert!(generated.code.contains(application), "{}", generated.code);
        assert_eq!(messages(&generated), Vec::<&str>::new());
    }
}

#[test]
fn reserved_words_keep_their_name_on_the_wire() {
    let source = document(
        &json!({}),
        &json!({ "class": { "type": "object", "required": ["class", "end"], "properties": {
            "class": { "type": "string" },
            "end": { "type": "string" },
            "page-size": { "type": "integer" }
        } } }),
    );
    for (backend, lines) in [
        (
            Backend::Rust,
            [
                "pub struct Class {",
                "pub class: String,",
                "#[serde(rename = \"page-size\", default,",
            ],
        ),
        (
            Backend::Python(PythonModels::Msgspec),
            [
                "class Class(msgspec.Struct,",
                "class_: str = msgspec.field(name=\"class\")",
                "page_size: int | None = msgspec.field(default=None, name=\"page-size\")",
            ],
        ),
        (
            Backend::TypeScript,
            [
                "export const ClassSchema = z.object({",
                "  class: z.string(),",
                "  \"page-size\": z.number().int().optional(),",
            ],
        ),
        (
            Backend::Ruby,
            [
                // `Class` would reopen the class of all classes.
                "class Class_ < Dry::Struct",
                "attribute :end, Types::String",
                "attribute? :\"page-size\", Types::Integer",
            ],
        ),
    ] {
        let code = generate(backend, &source).code;
        for line in lines {
            assert!(code.contains(line), "`{line}` is not in\n{code}");
        }
    }
}

#[test]
fn a_dataclass_reports_the_names_it_cannot_keep() {
    let source = document(
        &json!({}),
        &json!({ "Page": { "type": "object", "properties": { "page-size": { "type": "integer" } } } }),
    );
    let dataclass = generate(Backend::Python(PythonModels::Dataclass), &source);
    assert!(dataclass.code.contains("page_size: int | None = None"));
    assert_eq!(dataclass.diagnostics.len(), 1);
    assert_eq!(dataclass.diagnostics[0].pointer, "/components/schemas/Page");
    assert!(dataclass.diagnostics[0].message.contains("`page-size` was renamed"));
    let msgspec = generate(Backend::Python(PythonModels::Msgspec), &source);
    assert_eq!(messages(&msgspec), Vec::<&str>::new());
}

#[test]
fn limits_are_enforced_or_reported() {
    let source = document(
        &json!({}),
        &json!({ "Item": { "type": "object", "required": ["code"], "properties": {
            "code": { "type": "string", "minLength": 2, "pattern": "^\\p{L}+$" }
        } } }),
    );
    let lost_pattern = vec!["not enforced: `pattern`"];
    for (backend, line, expected) in [
        (
            Backend::Rust,
            "#[schemars(extend(\"minLength\" = 2, \"pattern\" = \"^\\\\p{L}+$\"))]",
            vec![],
        ),
        (
            Backend::Python(PythonModels::Dataclass),
            "    code: str\n",
            vec!["dataclass models do not enforce limits such as `minLength`"],
        ),
        (
            Backend::Python(PythonModels::Msgspec),
            "code: Annotated[str, msgspec.Meta(min_length=2)]",
            lost_pattern.clone(),
        ),
        (Backend::TypeScript, "code: z.string().min(2),", lost_pattern.clone()),
        (
            Backend::Ruby,
            "attribute :code, Types::String.constrained(min_size: 2)",
            lost_pattern,
        ),
    ] {
        let generated = generate(backend, &source);
        assert!(generated.code.contains(line), "`{line}` is not in\n{}", generated.code);
        assert_eq!(messages(&generated), expected, "{backend:?}");
    }
}

#[test]
fn recursive_types_are_declared_in_a_valid_order() {
    let source = document(
        &json!({}),
        &json!({
            "Node": { "type": "object", "required": ["child"], "properties": {
                "child": { "$ref": "#/components/schemas/Child" }
            } },
            "Child": { "oneOf": [{ "$ref": "#/components/schemas/Node" }, { "type": "string" }] }
        }),
    );
    for (backend, line) in [
        (Backend::Rust, "pub child: Box<Child>,"),
        (Backend::Python(PythonModels::Msgspec), "Child: TypeAlias = Node | str"),
        (
            Backend::TypeScript,
            "export const ChildSchema: z.ZodType<Child> = z.union([z.lazy(() => NodeSchema), z.string()]);",
        ),
        (Backend::Ruby, "Node = Class.new(Dry::Struct)"),
    ] {
        let code = generate(backend, &source).code;
        assert!(code.contains(line), "`{line}` is not in\n{code}");
    }
}

/// Every union refers to all the others, so the number of paths between them grows factorially.
#[test]
fn unions_that_refer_to_each_other_are_generated_in_bounded_time() {
    let names: Vec<String> = (0..24).map(|index| format!("Union{index}")).collect();
    let schemas: serde_json::Map<String, Value> = names
        .iter()
        .map(|name| {
            let others = names.iter().filter(|other| *other != name);
            let mut variants = vec![json!({ "type": "string" }), json!({ "type": "integer" })];
            variants.extend(others.map(|other| json!({ "$ref": format!("#/components/schemas/{other}") })));
            (name.clone(), json!({ "anyOf": variants }))
        })
        .collect();
    let source = document(&json!({}), &Value::Object(schemas));
    for backend in Backend::ALL {
        let generated = generate(backend, &source);
        assert!(generated.code.contains("Union23"), "{backend:?}");
    }
}

#[test]
fn the_routes_answer_with_the_documented_status() {
    let source = document(
        &json!({ "/notes": {
            "get": { "operationId": "listNotes", "responses": { "200": { "description": "OK" } } },
            "post": { "operationId": "addNote", "responses": { "201": { "description": "Created" } } }
        } }),
        &json!({}),
    );
    for (backend, with_status, without) in [
        (
            Backend::Python(PythonModels::Msgspec),
            "return _answer(201, await api_handlers.add_note())",
            "return await api_handlers.list_notes()",
        ),
        (
            Backend::Python(PythonModels::Dataclass),
            "return _answer(201, await api_handlers.add_note())",
            "return await api_handlers.list_notes()",
        ),
        (
            Backend::Ruby,
            "      answer(201, api_handlers.add_note)\n",
            "      api_handlers.list_notes\n",
        ),
    ] {
        let project = project(backend, &source);
        let routes = &project
            .files
            .iter()
            .find(|file| file.name == "routes")
            .expect("the routes")
            .code;
        for call in [with_status, without] {
            assert!(routes.contains(call), "`{call}` is not in\n{routes}");
        }
    }
}

#[test]
fn a_construct_without_code_is_an_error_in_strict_mode() {
    let source = document(
        &json!({ "/files": {
            "trace": { "operationId": "traceFiles", "responses": { "200": { "description": "OK" } } },
            "get": {
                "operationId": "getFiles",
                "requestBody": { "content": { "application/json": { "schema": { "type": "string" } } } },
                "responses": { "200": { "description": "OK" } }
            }
        } }),
        &json!({}),
    );
    let typescript = generate(Backend::TypeScript, &source);
    assert!(!typescript.code.contains("traceFiles"));
    assert_eq!(messages(&typescript).len(), 1);
    let python = generate(Backend::Python(PythonModels::Dataclass), &source);
    assert!(python.code.contains("async def trace_files()"));
    assert_eq!(
        messages(&python),
        ["the runtime does not pass the body of a `GET` request to the handler"]
    );

    let error = python.strict().expect_err("a diagnostic is an error");
    assert!(matches!(error, CodegenError::UnsupportedConstructs(found) if found.len() == 1));
    assert!(generate(Backend::Rust, &source).strict().is_ok());
}

/// A document with a union of `A` and `B`, which have these schemas for the property `kind`.
fn tagged_union(a: &Value, b: &Value) -> String {
    let variant = |kind: &Value, own: &str| {
        json!({
            "type": "object",
            "required": ["kind"],
            "properties": { "kind": kind, own: { "type": "string" } }
        })
    };
    document(
        &json!({}),
        &json!({
            "A": variant(a, "first"),
            "B": variant(b, "second"),
            "Either": {
                "oneOf": [{ "$ref": "#/components/schemas/A" }, { "$ref": "#/components/schemas/B" }],
                "discriminator": {
                    "propertyName": "kind",
                    "mapping": { "a": "#/components/schemas/A", "b": "#/components/schemas/B" }
                }
            }
        }),
    )
}

#[test]
fn a_discriminator_selects_the_variant() {
    let source = tagged_union(&json!({ "type": "string" }), &json!({ "const": "b" }));
    for (backend, expected) in [
        (
            Backend::Rust,
            r#"            Some("a") => serde_json::from_value(value).map(Self::A),
            Some("b") => serde_json::from_value(value).map(Self::B),"#,
        ),
        (
            Backend::Python(PythonModels::Dataclass),
            "    Either: TypeAlias = A | B\nelse:",
        ),
        (Backend::Python(PythonModels::Msgspec), r#"        (A, ("a",)),"#),
        (
            Backend::TypeScript,
            r#"z.discriminatedUnion("kind", [ASchema.extend({ kind: z.literal("a") }), BSchema])"#,
        ),
        (
            Backend::Ruby,
            r#"Either = Class.new(A) { attribute :kind, Types::String.enum("a") } | B"#,
        ),
    ] {
        let generated = generate(backend, &source);
        assert!(generated.code.contains(expected), "{backend:?}:\n{}", generated.code);
        assert_eq!(messages(&generated), Vec::<&str>::new(), "{backend:?}");
    }
}

#[test]
fn a_discriminator_that_selects_nothing_is_reported() {
    let source = tagged_union(&json!({ "const": "a" }), &json!({ "const": "a" }));
    for backend in Backend::ALL {
        let generated = generate(backend, &source);
        assert_eq!(
            messages(&generated),
            [
                "the first variant that matches is used instead of the discriminator, because the value `a` selects \
                 several variants"
            ],
            "{backend:?}"
        );
        assert!(!generated.code.contains("Any"), "{backend:?}:\n{}", generated.code);
    }
}

#[test]
fn a_recursive_variant_is_selected_by_its_tag() {
    let source = document(
        &json!({}),
        &json!({
            "Leaf": {
                "type": "object",
                "required": ["kind"],
                "properties": { "kind": { "const": "leaf" } }
            },
            "Branch": {
                "type": "object",
                "required": ["kind", "left"],
                "additionalProperties": false,
                "properties": { "kind": { "type": "string" }, "left": { "$ref": "#/components/schemas/Tree" } }
            },
            "Tree": {
                "oneOf": [{ "$ref": "#/components/schemas/Leaf" }, { "$ref": "#/components/schemas/Branch" }],
                "discriminator": { "propertyName": "kind" }
            }
        }),
    );
    for (backend, expected) in [
        (
            Backend::Rust,
            r#"Some("Branch") => serde_json::from_value(value).map(Self::Branch),"#,
        ),
        (
            Backend::TypeScript,
            r#"z.intersection(z.object({ kind: z.literal("Branch") }).passthrough(), "#,
        ),
        // The class that the union derives from `Branch` inherits only what `Branch` has by then.
        (
            Backend::Ruby,
            "Branch = Class.new(Dry::Struct) { schema schema.strict }",
        ),
        (Backend::Python(PythonModels::Msgspec), r#"(Branch, ("Branch",)),"#),
    ] {
        let code = generate(backend, &source).code;
        assert!(code.contains(expected), "{backend:?}:\n{code}");
    }
}

/// A document with one operation that has these requirements, and these schemes.
fn secured(security: &Value, schemes: &Value) -> String {
    json!({
        "openapi": "3.1.0",
        "info": { "title": "Test", "version": "1" },
        "paths": { "/notes": { "get": {
            "operationId": "listNotes",
            "security": security,
            "responses": { "204": { "description": "Done" } }
        } } },
        "components": { "securitySchemes": schemes }
    })
    .to_string()
}

#[test]
fn the_runtime_checks_a_token_and_a_key() {
    let source = secured(
        &json!([{ "token": ["editor"], "key": [] }]),
        &json!({
            "token": { "type": "http", "scheme": "bearer" },
            "key": { "type": "apiKey", "in": "header", "name": "X-Notes-Key" }
        }),
    );
    for (backend, checks) in [
        (
            Backend::Rust,
            [
                ".jwt_auth(security.token.clone())",
                "required_roles: vec![\"editor\".to_owned()],",
                ".api_key_auth(api_key(\"X-Notes-Key\", &security.key)?)",
            ],
        ),
        (
            Backend::Python(PythonModels::Msgspec),
            [
                "\"jwt_auth\": security.token",
                "AuthorizationConfig(required_roles=[\"editor\"], require_all=True)",
                "ApiKeyAuthConfig(enabled=True, keys=security.key, header_name=\"X-Notes-Key\")",
            ],
        ),
        (
            Backend::TypeScript,
            [
                "jwtAuth: security.token,",
                "authorization: { requiredRoles: [\"editor\"], requireAll: true },",
                "apiKeyAuth: { enabled: true, keys: security.key, headerName: \"X-Notes-Key\" },",
            ],
        ),
        (
            Backend::Ruby,
            [
                "jwt_auth: security.token",
                "AuthorizationConfig.new(required_roles: [\"editor\"], require_all: true)",
                "ApiKeyAuthConfig.new(enabled: true, keys: security.key, header_name: \"X-Notes-Key\")",
            ],
        ),
    ] {
        let project = project(backend, &source);
        assert_eq!(project.diagnostics, [], "{backend:?}");
        let routes = &project
            .files
            .iter()
            .find(|file| file.name == "routes")
            .expect("the routes")
            .code;
        for check in checks {
            assert!(routes.contains(check), "`{check}` is not in\n{routes}");
        }
    }
}

#[test]
fn a_secret_comes_from_the_environment() {
    let source = secured(
        &json!([{ "token": [], "key": [] }]),
        &json!({
            "token": { "type": "http", "scheme": "bearer" },
            "key": { "type": "apiKey", "in": "header", "name": "X-Notes-Key" }
        }),
    );
    for backend in Backend::ALL {
        for file in project(backend, &source).files {
            let reads = ["TOKEN_JWT_SECRET", "KEY_KEYS"].map(|variable| file.code.contains(variable));
            assert_eq!(reads, [file.owner == Owner::User; 2], "{backend:?} {}", file.name);
        }
    }
}

/// The user's file has to define the function, so an update of the document cannot open a route.
#[test]
fn a_scheme_that_the_runtime_cannot_check_gets_a_hook() {
    let schemes = [
        (
            "OAuth 2.0",
            json!({ "type": "oauth2", "flows": { "clientCredentials": {
                "tokenUrl": "https://auth.example.com/token", "scopes": {}
            } } }),
        ),
        (
            "OpenID Connect",
            json!({ "type": "openIdConnect", "openIdConnectUrl": "https://auth.example.com" }),
        ),
        ("mutual TLS", json!({ "type": "mutualTLS" })),
        ("HTTP Basic", json!({ "type": "http", "scheme": "basic" })),
        (
            "an API key in a cookie",
            json!({ "type": "apiKey", "in": "cookie", "name": "session" }),
        ),
        (
            "a bearer token in the format opaque",
            json!({ "type": "http", "scheme": "bearer", "bearerFormat": "opaque" }),
        ),
    ];
    for (mechanism, scheme) in schemes {
        let source = secured(&json!([{ "partner": [] }]), &json!({ "partner": scheme }));
        for backend in Backend::ALL {
            let hook = if backend == Backend::TypeScript {
                "authorizePartner"
            } else {
                "authorize_partner"
            };
            let project = project(backend, &source);
            let diagnostic = &project.diagnostics[0];
            assert_eq!(diagnostic.pointer, "/components/securitySchemes/partner");
            for part in ["`partner`", mechanism, hook] {
                assert!(diagnostic.message.contains(part), "{backend:?}: {}", diagnostic.message);
            }
            for name in ["routes", "handlers"] {
                let file = project.files.iter().find(|file| file.name == name).expect("a file");
                assert!(file.code.contains(hook), "{backend:?}: {}", file.code);
            }
        }
    }
}

#[test]
fn alternatives_are_reported() {
    let schemes = json!({
        "token": { "type": "http", "scheme": "bearer" },
        "certificate": { "type": "mutualTLS" }
    });
    for (security, checked, message) in [
        (
            json!([{ "certificate": [] }, { "token": [] }]),
            true,
            "the runtime accepts one alternative of `security`, which is `token`",
        ),
        (
            json!([{ "token": [] }, {}]),
            false,
            "the credentials are optional, so they are not checked and the handler does not learn who calls",
        ),
    ] {
        for backend in Backend::ALL {
            let generated = generate(backend, &secured(&security, &schemes));
            assert_eq!(messages(&generated), [message], "{backend:?}");
            assert_eq!(generated.code.contains("TOKEN_JWT_SECRET"), checked, "{backend:?}");
        }
    }
}

#[test]
fn an_operation_can_drop_the_global_requirement() {
    let operation = |security: Option<Value>| {
        let mut operation = json!({ "responses": { "204": { "description": "Done" } } });
        if let Some(security) = security {
            operation["security"] = security;
        }
        json!({ "get": operation })
    };
    let source = json!({
        "openapi": "3.1.0",
        "info": { "title": "Test", "version": "1" },
        "security": [{ "token": [] }],
        "paths": { "/secured": operation(None), "/open": operation(Some(json!([]))) },
        "components": { "securitySchemes": { "token": { "type": "http", "scheme": "bearer" } } }
    })
    .to_string();
    let code = generate(Backend::Python(PythonModels::Msgspec), &source).code;
    assert!(code.contains("@app.get(\"/secured\", middleware={\"jwt_auth\": security.token})"));
    assert!(code.contains("@app.get(\"/open\")\n"));
}
