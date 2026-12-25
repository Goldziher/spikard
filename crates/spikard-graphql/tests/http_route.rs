//! GraphQL over HTTP: a user-defined schema mounted on the built-in server's router.

// ~keep `#[Object]` requires every resolver to be `async` and to take `&self`.
#![allow(clippy::unused_async, clippy::unused_self, clippy::use_self)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_graphql::{Context, EmptySubscription, Object, Schema, SchemaBuilder, SimpleObject};
use axum::http::Method as HttpMethod;
use serde_json::{Value, json};
use spikard_graphql::{
    DynamicGraphQLHandler, DynamicSchemaConfig, GraphQLExecutor, GraphQLHandler, SchemaConfig, build_dynamic_schema,
};
use spikard_http::server::build_router_with_handlers_and_config;
use spikard_http::testing::{ResponseSnapshot, TestClient};
use spikard_http::{Handler, Method, Route, ServerConfig};

const MAX_BODY_BYTES: usize = 1_048_576;
const DEPTH_CODE: &str = "GRAPHQL_DEPTH_LIMIT_EXCEEDED";
const COMPLEXITY_CODE: &str = "GRAPHQL_COMPLEXITY_LIMIT_EXCEEDED";

#[derive(SimpleObject)]
struct Book {
    id: i32,
    title: String,
}

struct Node;

#[Object]
impl Node {
    async fn child(&self) -> Node {
        Node
    }

    async fn name(&self) -> &'static str {
        "leaf"
    }
}

struct Query;

#[Object]
impl Query {
    async fn book(&self, id: i32) -> Book {
        Book {
            id,
            title: format!("Book {id}"),
        }
    }

    async fn node(&self, ctx: &Context<'_>) -> Node {
        count_resolver_call(ctx);
        Node
    }

    async fn version(&self, ctx: &Context<'_>) -> &'static str {
        count_resolver_call(ctx);
        "1"
    }

    async fn echo(&self, text: String) -> String {
        text
    }

    /// The message mentions "depth" and "complex" but is not a limit rejection.
    async fn survey(&self) -> async_graphql::Result<String> {
        Err(async_graphql::Error::new("complex terrain: water depth unknown"))
    }
}

struct Mutation;

#[Object]
impl Mutation {
    async fn add_book(&self, title: String) -> Book {
        Book { id: 7, title }
    }
}

fn count_resolver_call(ctx: &Context<'_>) {
    ctx.data_unchecked::<Arc<AtomicUsize>>().fetch_add(1, Ordering::SeqCst);
}

/// A client for the built-in server with the user schema on `/graphql`.
struct Server {
    client: TestClient,
    resolver_calls: Arc<AtomicUsize>,
}

impl Server {
    /// Mount the schema the way an application does when it sets no limits.
    fn with_defaults() -> Self {
        Self::mount(GraphQLExecutor::new, graphql_route())
    }

    fn with_config(config: &SchemaConfig) -> Self {
        Self::mount(|builder| GraphQLExecutor::with_config(builder, config), graphql_route())
    }

    fn mount(
        executor: impl FnOnce(
            SchemaBuilder<Query, Mutation, EmptySubscription>,
        ) -> GraphQLExecutor<Query, Mutation, EmptySubscription>,
        route: Route,
    ) -> Self {
        let resolver_calls = Arc::new(AtomicUsize::new(0));
        let builder = Schema::build(Query, Mutation, EmptySubscription).data(Arc::clone(&resolver_calls));
        let handler = GraphQLHandler::new(Arc::new(executor(builder)));
        Self {
            client: client_for(Arc::new(handler), route),
            resolver_calls,
        }
    }

    async fn execute(&self, query: &str) -> Value {
        self.execute_request(&json!({ "query": query })).await
    }

    /// POST a GraphQL request and return the response body, which must be a 200 GraphQL response.
    async fn execute_request(&self, request: &Value) -> Value {
        graphql_body(&post(&self.client, request.to_string()).await)
    }

    fn resolver_calls(&self) -> usize {
        self.resolver_calls.load(Ordering::SeqCst)
    }
}

fn graphql_route() -> Route {
    Route {
        method: Method::Post,
        path: "/graphql".to_string(),
        handler_name: "graphql".to_string(),
        ..Default::default()
    }
}

fn client_for(handler: Arc<dyn Handler>, route: Route) -> TestClient {
    let router = build_router_with_handlers_and_config(vec![(route, handler)], ServerConfig::default(), Vec::new())
        .expect("router builds");
    TestClient::from_router(router).expect("test client builds")
}

async fn post(client: &TestClient, body: String) -> ResponseSnapshot {
    let headers = vec![("content-type".to_string(), "application/json".to_string())];
    client
        .request_raw(HttpMethod::POST, "/graphql", body.into(), None, Some(headers))
        .await
        .expect("server responds")
}

fn graphql_body(response: &ResponseSnapshot) -> Value {
    assert_eq!(response.status, 200);
    assert_eq!(response.header("content-type"), Some("application/json"));
    response.json().expect("body is JSON")
}

fn assert_problem(response: &ResponseSnapshot, status: u16) -> Value {
    assert_eq!(response.status, status);
    let content_type = response.header("content-type").expect("content type is set");
    assert!(content_type.starts_with("application/problem+json"), "{content_type}");
    let problem: Value = response.json().expect("problem is JSON");
    assert_eq!(problem["status"], status);
    problem
}

fn error_code(body: &Value) -> &Value {
    &body["errors"][0]["extensions"]["code"]
}

/// A query whose deepest field is `depth` levels below the operation (at least 2).
fn nested_query(depth: usize) -> String {
    format!("{{ node {}{{ name {}", "{ child ".repeat(depth - 2), "} ".repeat(depth))
}

/// A query selecting `count` aliased fields, each of complexity 1.
fn aliased_query(count: usize) -> String {
    let fields: Vec<String> = (0..count).map(|index| format!("v{index}: version")).collect();
    format!("{{ {} }}", fields.join(" "))
}

#[tokio::test]
async fn query_returns_data() {
    let body = Server::with_defaults().execute("{ book(id: 1) { id title } }").await;

    assert_eq!(body, json!({"data": {"book": {"id": 1, "title": "Book 1"}}}));
}

#[tokio::test]
async fn mutation_returns_data() {
    let body = Server::with_defaults()
        .execute(r#"mutation { addBook(title: "Dune") { id title } }"#)
        .await;

    assert_eq!(body, json!({"data": {"addBook": {"id": 7, "title": "Dune"}}}));
}

#[tokio::test]
async fn variables_reach_the_resolver() {
    let body = Server::with_defaults()
        .execute_request(&json!({
            "query": "query Get($id: Int!) { book(id: $id) { title } }",
            "variables": {"id": 42}
        }))
        .await;

    assert_eq!(body, json!({"data": {"book": {"title": "Book 42"}}}));
}

#[tokio::test]
async fn operation_name_selects_the_operation() {
    let body = Server::with_defaults()
        .execute_request(&json!({
            "query": "query First { book(id: 1) { id } } query Second { book(id: 2) { id } }",
            "operationName": "Second"
        }))
        .await;

    assert_eq!(body, json!({"data": {"book": {"id": 2}}}));
}

#[tokio::test]
async fn validation_error_uses_the_errors_array() {
    let body = Server::with_defaults().execute("{ nope }").await;

    assert_eq!(body["data"], Value::Null);
    assert_eq!(body["errors"].as_array().map(Vec::len), Some(1));
    let message = body["errors"][0]["message"].as_str().expect("message");
    assert!(
        message.starts_with(r#"Unknown field "nope" on type "Query"."#),
        "{message}"
    );
}

#[tokio::test]
async fn resolver_error_keeps_its_message_and_path() {
    let body = Server::with_defaults().execute("{ survey }").await;

    assert_eq!(body["errors"].as_array().map(Vec::len), Some(1));
    assert_eq!(body["errors"][0]["message"], "complex terrain: water depth unknown");
    assert_eq!(body["errors"][0]["path"], json!(["survey"]));
}

#[tokio::test]
async fn malformed_requests_are_problems() {
    let server = Server::with_defaults();

    for body in ["{not json", r#"{"variables": {}}"#] {
        let problem = assert_problem(&post(&server.client, body.to_string()).await, 400);
        assert_eq!(problem["code"], "REQUEST_HANDLING_ERROR", "body: {body}");
    }
}

#[tokio::test]
async fn request_over_the_handler_limit_is_a_problem() {
    let server = Server::with_defaults();
    let query = format!("{{ version }} #{}", "x".repeat(MAX_BODY_BYTES));

    let problem = assert_problem(&post(&server.client, json!({ "query": query }).to_string()).await, 413);

    assert_eq!(problem["code"], "PAYLOAD_TOO_LARGE");
    assert_eq!(server.resolver_calls(), 0);
}

#[tokio::test]
async fn request_over_the_route_limit_is_a_problem() {
    let route = Route {
        body_limit: Some(64),
        ..graphql_route()
    };
    let server = Server::mount(GraphQLExecutor::new, route);
    let query = format!("{{ version }} #{}", "x".repeat(64));

    assert_problem(&post(&server.client, json!({ "query": query }).to_string()).await, 413);

    assert_eq!(server.resolver_calls(), 0);
}

#[tokio::test]
async fn default_depth_limit_rejects_before_execution() {
    let server = Server::with_defaults();
    // ~keep 16 hits the depth limit, 40 async-graphql's recursion cap and 100 the parser's cap.
    for depth in [16, 40, 100] {
        let body = server.execute(&nested_query(depth)).await;
        assert_eq!(error_code(&body), DEPTH_CODE, "depth {depth}: {body}");
        assert!(body.get("data").is_none(), "depth {depth}: {body}");
    }
    assert_eq!(server.resolver_calls(), 0);

    let body = server.execute(&nested_query(15)).await;
    assert!(body.get("errors").is_none(), "{body}");
    assert_eq!(server.resolver_calls(), 1);
}

#[tokio::test]
async fn fragments_count_towards_the_depth_limit() {
    let server = Server::with_defaults();
    let query = format!(
        "query {{ node {{ ...Deep }} }} fragment Deep on Node {{ child {}{{ name {}}}",
        "{ child ".repeat(13),
        "} ".repeat(14)
    );

    let body = server.execute(&query).await;

    assert_eq!(error_code(&body), DEPTH_CODE, "{body}");
    assert_eq!(server.resolver_calls(), 0);
}

#[tokio::test]
async fn default_complexity_limit_rejects_before_execution() {
    let server = Server::with_defaults();

    let body = server.execute(&aliased_query(1001)).await;
    assert_eq!(error_code(&body), COMPLEXITY_CODE, "{body}");
    assert_eq!(server.resolver_calls(), 0);

    let body = server.execute(&aliased_query(1000)).await;
    assert!(body.get("errors").is_none(), "{:?}", body["errors"]);
    assert_eq!(server.resolver_calls(), 1000);
}

#[tokio::test]
async fn configured_limits_are_enforced_on_the_route() {
    let mut config = SchemaConfig::default();
    config.set_depth_limit(3).set_complexity_limit(4);
    let server = Server::with_config(&config);

    let body = server.execute(&nested_query(4)).await;
    assert_eq!(error_code(&body), DEPTH_CODE, "{body}");
    let body = server.execute(&aliased_query(5)).await;
    assert_eq!(error_code(&body), COMPLEXITY_CODE, "{body}");
    assert_eq!(server.resolver_calls(), 0);

    let body = server.execute(&nested_query(3)).await;
    assert!(body.get("errors").is_none(), "{body}");
}

#[tokio::test]
async fn raised_limits_admit_queries_the_defaults_reject() {
    let mut config = SchemaConfig::default();
    config.set_depth_limit(40).set_complexity_limit(2000);
    let server = Server::with_config(&config);

    // ~keep 40 is past async-graphql's default recursion cap of 32, which must rise with the limit.
    let body = server.execute(&nested_query(40)).await;
    assert!(body.get("errors").is_none(), "{body}");
    let body = server.execute(&aliased_query(1500)).await;
    assert!(body.get("errors").is_none(), "{:?}", body["errors"]);
}

#[tokio::test]
async fn introspection_is_rejected_by_default_and_works_when_enabled() {
    for query in [
        "{ __schema { queryType { name } } }",
        r#"{ __type(name: "Book") { name } }"#,
        "{ alias: __schema { queryType { name } } }",
        "{ ... on Query { __schema { queryType { name } } } }",
        "{ ...Meta } fragment Meta on Query { __schema { queryType { name } } }",
        "query A { version } query B { __schema { queryType { name } } }",
    ] {
        let body = Server::with_defaults().execute(query).await;
        assert_eq!(error_code(&body), "GRAPHQL_INTROSPECTION_DISABLED", "{body}");
    }

    let body = Server::with_config(&SchemaConfig::development())
        .execute("{ __schema { queryType { name } } }")
        .await;
    assert_eq!(body, json!({"data": {"__schema": {"queryType": {"name": "Query"}}}}));
}

#[tokio::test]
async fn introspection_names_outside_a_selection_are_not_introspection() {
    let server = Server::with_defaults();
    for query in [
        r#"{ echo(text: "__type") }"#,
        "# __schema\n{ echo(text: \"__type\") }",
        r#"{ __schema: echo(text: "__type") }"#,
        r#"query __type { echo(text: "__type") }"#,
    ] {
        let body = server.execute(query).await;
        assert!(body.get("errors").is_none(), "{query}: {body}");
        let data = body["data"].as_object().expect("data is an object");
        assert!(data.values().eq([&json!("__type")]), "{query}: {body}");
    }
}

#[tokio::test]
async fn full_introspection_query_fits_the_default_limits() {
    // ~keep The query GraphQL clients send, with their nine `ofType` levels.
    let type_ref = format!("kind name {}{}", "ofType { kind name ".repeat(9), "} ".repeat(9));
    let query = format!(
        "query {{ __schema {{ queryType {{ name }} mutationType {{ name }} types {{ ...FullType }} \
         directives {{ name locations args {{ ...InputValue }} }} }} }} \
         fragment FullType on __Type {{ kind name description \
         fields(includeDeprecated: true) {{ name args {{ ...InputValue }} type {{ ...TypeRef }} }} \
         inputFields {{ ...InputValue }} interfaces {{ ...TypeRef }} \
         enumValues(includeDeprecated: true) {{ name }} possibleTypes {{ ...TypeRef }} }} \
         fragment InputValue on __InputValue {{ name description type {{ ...TypeRef }} defaultValue }} \
         fragment TypeRef on __Type {{ {type_ref} }}"
    );

    let body = Server::with_config(&SchemaConfig::development()).execute(&query).await;

    assert!(body.get("errors").is_none(), "{}", body["errors"]);
    let types = body["data"]["__schema"]["types"].as_array().expect("types");
    assert!(types.iter().any(|entry| entry["name"] == "Book"));
}

#[tokio::test]
async fn sdl_route_enforces_the_same_defaults() {
    let schema = build_dynamic_schema(
        "type Query { node: Node version: String } type Node { child: Node name: String }",
        json!({}),
        &DynamicSchemaConfig::default(),
    )
    .expect("schema builds");
    let client = client_for(Arc::new(DynamicGraphQLHandler::new(schema)), graphql_route());
    let send = |query: String| post(&client, json!({ "query": query }).to_string());

    let body = graphql_body(&send(nested_query(15)).await);
    assert_eq!(body, json!({"data": {"node": null}}));

    for depth in [16, 40, 100] {
        let body = graphql_body(&send(nested_query(depth)).await);
        assert_eq!(error_code(&body), DEPTH_CODE, "depth {depth}: {body}");
    }

    let body = graphql_body(&send(aliased_query(1001)).await);
    assert_eq!(error_code(&body), COMPLEXITY_CODE, "{body}");

    let body = graphql_body(&send("{ __schema { queryType { name } } }".to_string()).await);
    assert_eq!(body["data"], Value::Null);
    assert_eq!(body["errors"].as_array().map(Vec::len), Some(1));

    let oversized = format!("{{ version }} #{}", "x".repeat(MAX_BODY_BYTES));
    assert_problem(&send(oversized).await, 413);
}
