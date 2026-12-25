//! The Elixir preview for OpenAPI: recursive schemas, type names and parameters, and what it reports.

use spikard_cli::codegen::{DtoConfig, TargetLanguage, generate_from_openapi};
use spikard_codegen::backend::Generated;
use tempfile::tempdir;

fn openapi(document: &str) -> Generated {
    let directory = tempdir().expect("temp dir");
    let schema = directory.path().join("openapi.yaml");
    std::fs::write(&schema, document).expect("write schema");
    generate_from_openapi(&schema, TargetLanguage::Elixir, &DtoConfig::default()).expect("generation should succeed")
}

fn assert_contains(code: &str, expected: &[&str]) {
    for text in expected {
        assert!(code.contains(text), "no {text:?} in:\n{code}");
    }
}

fn assert_reported(generated: &Generated, pointer: &str, message: &str) {
    assert!(
        generated
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.pointer == pointer && diagnostic.message == message),
        "no report about {pointer} with {message:?} in {:#?}",
        generated.diagnostics
    );
}

/// A schema that contains itself in a list, two that contain each other, and one behind an alias.
const RECURSIVE: &str = r##"
openapi: 3.0.3
info: { title: Recursive, version: 1.0.0 }
paths:
  /categories:
    get:
      operationId: getCategory
      responses:
        "200":
          description: A category
          content:
            application/json:
              schema: { $ref: "#/components/schemas/Category" }
  /authors:
    get:
      operationId: getAuthor
      responses:
        "200":
          description: An author
          content:
            application/json:
              schema: { $ref: "#/components/schemas/Author" }
components:
  schemas:
    Category:
      type: object
      required: [name, children]
      properties:
        name: { type: string }
        children:
          type: array
          items: { $ref: "#/components/schemas/Category" }
    Author:
      type: object
      properties:
        book: { $ref: "#/components/schemas/Publication" }
    Publication: { $ref: "#/components/schemas/Book" }
    Book:
      type: object
      required: [author]
      properties:
        author: { $ref: "#/components/schemas/Author" }
"##;

#[test]
fn recursive_schemas_refer_to_named_types() {
    let generated = openapi(RECURSIVE);
    assert_contains(
        &generated.code,
        &[
            "@type category :: %{required(:name) => String.t(), required(:children) => [category()]}",
            "@type author :: %{optional(:book) => book() | nil}",
            "@type book :: %{required(:author) => author()}",
        ],
    );
}

#[test]
fn the_placeholder_of_a_recursive_schema_ends() {
    let generated = openapi(RECURSIVE);
    assert_contains(&generated.code, &["\"children\" => []", "\"book\" => nil"]);
}

#[test]
fn the_schema_of_a_body_has_the_components_it_refers_to() {
    let generated = openapi(RECURSIVE);
    let attribute = |name: &str| {
        let start = format!("  @{name} %{{\n");
        let (_, rest) = generated.code.split_once(&start).expect("the attribute");
        rest.split_once("\n  }\n").expect("the end of the attribute").0
    };
    let category = attribute("get_category_response_schema");
    assert_contains(category, &["\"components\" => %{", "\"Category\" => %{"]);
    assert!(!category.contains("\"Author\" => %{"), "{category}");
    assert_contains(
        attribute("get_author_response_schema"),
        &["\"Author\" => %{", "\"Publication\" => %{", "\"Book\" => %{"],
    );
    assert!(
        !generated
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("body is not validated")),
        "{:#?}",
        generated.diagnostics
    );
}

#[test]
fn bodies_with_a_reference_that_does_not_resolve_are_reported() {
    let generated = openapi(
        r##"
openapi: 3.0.3
info: { title: Outside, version: 1.0.0 }
paths:
  /notes:
    post:
      operationId: addNote
      requestBody:
        content:
          application/json:
            schema: { type: array, items: { $ref: "shared.yaml#/Note" } }
      responses:
        "201":
          description: A note
          content:
            application/json:
              schema: { $ref: "shared.yaml#/Note" }
"##,
    );
    let operation = "/paths/~1notes/post";
    assert_reported(
        &generated,
        &format!("{operation}/requestBody"),
        "the request body is not validated: the reference `shared.yaml#/Note` does not lead to a component schema",
    );
    assert_reported(
        &generated,
        &format!("{operation}/responses/201"),
        "the response body is not validated: its schema is not a component",
    );
    assert!(!generated.code.contains("_schema: @"), "{}", generated.code);
    assert_contains(
        &generated.code,
        &["_body = Spikard.Request.get_body(request)", "Response.status(201)"],
    );
}

#[test]
fn the_placeholder_of_schemas_that_all_refer_to_each_other_is_small() {
    const SCHEMAS: usize = 8;
    let schemas = (0..SCHEMAS)
        .map(|index| {
            let properties = (0..SCHEMAS)
                .filter(|other| *other != index)
                .map(|other| format!("        p{other}: {{ $ref: \"#/components/schemas/Node{other}\" }}\n"))
                .collect::<Vec<_>>()
                .concat();
            format!("    Node{index}:\n      type: object\n      properties:\n{properties}")
        })
        .collect::<Vec<_>>()
        .concat();
    let generated = openapi(&format!(
        r##"
openapi: 3.0.3
info: {{ title: Graph, version: 1.0.0 }}
paths:
  /nodes:
    get:
      operationId: getNode
      responses:
        "200":
          description: A node
          content:
            application/json:
              schema: {{ $ref: "#/components/schemas/Node0" }}
components:
  schemas:
{schemas}"##
    ));
    let (_, handler) = generated.code.split_once("def get_node(").expect("the handler");
    // The response and the 50 references that a placeholder follows have seven properties each.
    assert_eq!(handler.matches(" => ").count(), 51 * (SCHEMAS - 1));
}

#[test]
fn a_component_does_not_redefine_a_built_in_type() {
    let names = [
        "List",
        "Map",
        "Node",
        "Module",
        "Function",
        "Reference",
        "Number",
        "Timeout",
        "String",
        "Keyword",
    ];
    let schemas = names.map(|name| format!("    {name}: {{ type: object }}")).join("\n");
    let document = format!(
        r##"
openapi: 3.0.3
info: {{ title: Names, version: 1.0.0 }}
paths: {{}}
components:
  schemas:
{schemas}
    List2: {{ type: object }}
    Holder: {{ type: object, properties: {{ list: {{ $ref: "#/components/schemas/List" }} }} }}
"##
    );

    let code = openapi(&document).code;
    for name in names {
        let name = name.to_lowercase();
        assert!(
            !code.contains(&format!("@type {name} ::")),
            "`{name}` is built in:\n{code}"
        );
        assert_contains(&code, &[&format!("@type {name}2 :: map()")]);
    }
    assert_contains(&code, &["optional(:list) => list2() | nil"]);
    let types: Vec<&str> = code.lines().filter(|line| line.starts_with("  @type list")).collect();
    assert_eq!(types.len(), 2, "`List` and `List2` have a type each: {types:?}");
    assert_ne!(types[0], types[1]);
}

#[test]
fn a_union_is_any_term_and_an_all_of_is_a_map() {
    let code = openapi(
        r#"
openapi: 3.1.0
info: { title: Unions, version: 1.0.0 }
paths: {}
components:
  schemas:
    Choice: { oneOf: [{ type: string }, { type: object }] }
    Either: { anyOf: [{ type: string }, { type: integer }] }
    Mixed: { type: [string, integer] }
    Combined: { allOf: [{ type: object }, { type: object }] }
"#,
    )
    .code;
    assert_contains(
        &code,
        &[
            "@type choice :: term()\n",
            "@type either :: term()\n",
            "@type mixed :: term()\n",
            "@type combined :: map()\n",
        ],
    );
}

const PARAMETERS: &str = r##"
openapi: 3.0.3
info: { title: Parameters, version: 1.0.0 }
paths:
  /posts/{post-id}:
    parameters:
      - { name: post-id, in: path, required: true, schema: { type: integer } }
      - $ref: "#/components/parameters/Tenant"
      - { name: limit, in: query, schema: { type: string } }
    get:
      operationId: getPost
      parameters:
        - { name: limit, in: query, schema: { type: integer } }
        - $ref: "#/components/parameters/Session"
      responses: { "204": { description: Nothing } }
components:
  parameters:
    Tenant: { name: X-Tenant, in: header, required: true, schema: { type: string } }
    Session: { $ref: "#/components/parameters/SessionCookie" }
    SessionCookie: { name: session, in: cookie, schema: { type: string } }
"##;

#[test]
fn parameters_of_the_path_item_and_behind_references_reach_the_handler() {
    let generated = openapi(PARAMETERS);
    assert_contains(
        &generated.code,
        &[
            "get(\"/posts/:post_id\"",
            "parameter_schema: @get_post_params_schema",
            "_post_id = coerce_integer_param!(Spikard.Request.get_path_param(request, \"post_id\"), \"post-id\")",
            "_x_tenant = Spikard.Request.get_header(request, \"X-Tenant\")",
            "_limit = coerce_integer_param!(Spikard.Request.get_query_param(request, \"limit\"), \"limit\")",
            "_session = Spikard.Request.get_cookie(request, \"session\")",
        ],
    );
    assert_eq!(
        generated.code.matches("get_query_param(request, \"limit\")").count(),
        1,
        "the parameter of the operation replaces the one of the path item"
    );
    assert!(generated.diagnostics.is_empty(), "{:#?}", generated.diagnostics);
}

#[test]
fn parameters_that_the_schema_cannot_hold_are_reported() {
    let generated = openapi(
        r##"
openapi: 3.0.3
info: { title: Parameters, version: 1.0.0 }
paths:
  /posts/{id}:
    parameters:
      - { name: id, in: path, required: true, schema: { type: integer } }
      - { name: filter, in: query, style: deepObject, schema: { type: object } }
    get:
      operationId: getPost
      parameters:
        - { name: id, in: query, schema: { type: string } }
        - { name: tags, in: query, explode: false, schema: { type: array, items: { type: string } } }
        - { name: range, in: header, content: { application/json: { schema: { type: string } } } }
        - $ref: "#/paths/~1posts~1{id}/parameters/0"
      responses: { "204": { description: Nothing } }
    delete:
      operationId: deletePost
      responses: { "204": { description: Nothing } }
  /files/{name}.txt:
    get:
      operationId: getFile
      parameters:
        - { name: name, in: path, required: true, schema: { type: string } }
      responses: { "204": { description: Nothing } }
  /x/{a}-{b}:
    get:
      operationId: getPair
      parameters:
        - { name: a, in: path, required: true, schema: { type: string } }
        - { name: b, in: path, required: true, schema: { type: string } }
      responses: { "204": { description: Nothing } }
"##,
    );
    let post = "/paths/~1posts~1{id}";
    for (pointer, message) in [
        (
            format!("{post}/parameters/1"),
            "the query parameter `filter` is not validated: it is neither a single value nor a list of them",
        ),
        (
            format!("{post}/get/parameters/0"),
            "the query parameter `id` is not validated: a path parameter has the same name",
        ),
        (
            format!("{post}/get/parameters/1"),
            "the query parameter `tags` is not validated: a list is only read from a repeated query parameter",
        ),
        (
            format!("{post}/get/parameters/2"),
            "the header parameter `range` is not validated: a value with a media type is not decoded",
        ),
        (
            format!("{post}/get/parameters/3"),
            "the parameter `#/paths/~1posts~1{id}/parameters/0` is not a component; it was left out",
        ),
        (
            "/paths/~1files~1{name}.txt/get/parameters/0".to_string(),
            "the path parameter `name` is not validated: the route does not capture it, because its placeholder is \
             not a whole segment of the path, so the handler has no value for it",
        ),
        (
            "/paths/~1x~1{a}-{b}/get/parameters/0".to_string(),
            "the path parameter `a` is not validated: the route does not capture it, because its placeholder is \
             not a whole segment of the path, so the handler has no value for it",
        ),
        (
            "/paths/~1x~1{a}-{b}/get/parameters/1".to_string(),
            "the path parameter `b` is not validated: the route does not capture it, because its placeholder is \
             not a whole segment of the path, so the handler has no value for it",
        ),
    ] {
        assert_reported(&generated, &pointer, message);
    }
    assert_eq!(
        generated.diagnostics.len(),
        8,
        "a parameter of the path item is reported once: {:#?}",
        generated.diagnostics
    );
    assert_contains(&generated.code, &["get \"/x/{a}-{b}\", &Handlers.get_pair/1"]);
    // Both parameters named `id` are read, each into a variable of its own.
    assert_contains(
        &generated.code,
        &[
            "_id = coerce_integer_param!(Spikard.Request.get_path_param(request, \"id\"), \"id\")",
            "_id2 = Spikard.Request.get_query_param(request, \"id\")",
        ],
    );
}

#[test]
fn bodies_behind_a_reference_are_read() {
    let generated = openapi(
        r##"
openapi: 3.0.3
info: { title: Bodies, version: 1.0.0 }
paths:
  /notes:
    post:
      operationId: addNote
      requestBody: { $ref: "#/components/requestBodies/Note" }
      responses:
        "201": { $ref: "#/components/responses/Note" }
components:
  requestBodies:
    Note: { content: { application/json: { schema: { type: string } } } }
  responses:
    Note: { description: A note, content: { application/json: { schema: { type: string } } } }
"##,
    );
    assert_contains(
        &generated.code,
        &[
            "request_schema: @add_note_request_schema",
            "response_schema: @add_note_response_schema",
            "status: 201",
        ],
    );
}
