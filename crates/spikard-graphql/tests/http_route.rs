//! GraphQL over HTTP: a user-defined schema mounted on the built-in server's router.

// ~keep `#[Object]` requires every resolver to be `async` and to take `&self`.
#![allow(clippy::unused_async, clippy::unused_self, clippy::use_self)]

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use async_graphql::{Context, EmptySubscription, Object, Schema, SchemaBuilder, SimpleObject};
use axum::http::Method as HttpMethod;
use serde_json::{Value, json};
use spikard_graphql::{
    DynamicGraphQLHandler, DynamicSchemaConfig, GraphQLError, GraphQLExecutor, GraphQLHandler, GraphQLRequestContext,
    SchemaConfig, build_dynamic_schema,
};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::testing::{ResponseSnapshot, TestClient};
use spikard_http::{Handler, HandlerResult, JwtConfig, Method, RequestData, Route, ServerConfig};

const DEPTH_CODE: &str = "GRAPHQL_DEPTH_LIMIT_EXCEEDED";
const COMPLEXITY_CODE: &str = "GRAPHQL_COMPLEXITY_LIMIT_EXCEEDED";

const JWT_SECRET: &str = "test-secret-key-do-not-use-in-production";
/// The HS256 token of the fixtures: signed with `JWT_SECRET` for the subject `user123`.
const JWT_TOKEN: &str = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJ1c2VyMTIzIiwiZXhwIjoyNjI2NzgzOTQ2LCJpYXQiOjE3NjI3ODM5NDYsImF1ZCI6WyJodHRwczovL2FwaS5leGFtcGxlLmNvbSJdLCJpc3MiOiJodHRwczovL2F1dGguZXhhbXBsZS5jb20ifQ.TpRpCJeXROQ12-ehRCVZm6EgN7Dn6QpfoekxJvnzgQg";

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

    async fn header(&self, ctx: &Context<'_>, name: String) -> async_graphql::Result<Option<String>> {
        let context = ctx.data::<GraphQLRequestContext>()?;
        Ok(context
            .request()
            .header(name.as_str())
            .and_then(|value| value.to_str().ok())
            .map(str::to_string))
    }

    async fn cookie(&self, ctx: &Context<'_>, name: String) -> async_graphql::Result<Option<String>> {
        let context = ctx.data::<GraphQLRequestContext>()?;
        Ok(context.request().cookie(&name).map(str::to_string))
    }

    async fn subject(&self, ctx: &Context<'_>) -> async_graphql::Result<Option<String>> {
        let context = ctx.data::<GraphQLRequestContext>()?;
        Ok(context.claims().map(|claims| claims.sub.clone()))
    }

    async fn dependency(&self, ctx: &Context<'_>, name: String) -> async_graphql::Result<Option<String>> {
        let context = ctx.data::<GraphQLRequestContext>()?;
        let dependencies = context.request().dependencies();
        Ok(dependencies
            .and_then(|dependencies| dependencies.get::<String>(&name))
            .map(|value| String::clone(&value)))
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
    async fn add_book(&self, ctx: &Context<'_>, title: String) -> Book {
        count_resolver_call(ctx);
        Book { id: 7, title }
    }
}

fn count_resolver_call(ctx: &Context<'_>) {
    ctx.data_unchecked::<Arc<AtomicUsize>>().fetch_add(1, Ordering::SeqCst);
}

/// A client for the built-in server with the user schema on `/graphql`, over GET and POST.
struct Server {
    client: TestClient,
    resolver_calls: Arc<AtomicUsize>,
}

impl Server {
    /// Mount the schema the way an application does when it sets no limits.
    fn with_defaults() -> Self {
        Self::with_server_config(ServerConfig::default())
    }

    fn with_config(config: &SchemaConfig) -> Self {
        Self::mount(
            |builder| GraphQLExecutor::with_config(builder, config),
            graphql_routes(),
            ServerConfig::default(),
        )
    }

    fn with_server_config(server_config: ServerConfig) -> Self {
        Self::mount(GraphQLExecutor::new, graphql_routes(), server_config)
    }

    fn mount(
        executor: impl FnOnce(
            SchemaBuilder<Query, Mutation, EmptySubscription>,
        ) -> GraphQLExecutor<Query, Mutation, EmptySubscription>,
        routes: Vec<Route>,
        server_config: ServerConfig,
    ) -> Self {
        let resolver_calls = Arc::new(AtomicUsize::new(0));
        let builder = Schema::build(Query, Mutation, EmptySubscription).data(Arc::clone(&resolver_calls));
        let handler = GraphQLHandler::new(Arc::new(executor(builder)));
        Self {
            client: client_for(&(Arc::new(handler) as Arc<dyn Handler>), routes, server_config),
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

    /// GET with the parameters of a GraphQL request in the URL.
    async fn get(&self, parameters: &[(&str, &str)]) -> ResponseSnapshot {
        let parameters = parameters
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect();
        self.client
            .get("/graphql", Some(parameters), None)
            .await
            .expect("server responds")
    }

    fn resolver_calls(&self) -> usize {
        self.resolver_calls.load(Ordering::SeqCst)
    }
}

fn graphql_route(method: Method) -> Route {
    Route {
        method,
        path: "/graphql".to_string(),
        handler_name: "graphql".to_string(),
        ..Default::default()
    }
}

fn graphql_routes() -> Vec<Route> {
    vec![graphql_route(Method::Get), graphql_route(Method::Post)]
}

fn client_for(handler: &Arc<dyn Handler>, routes: Vec<Route>, config: ServerConfig) -> TestClient {
    let routes = routes.into_iter().map(|route| (route, Arc::clone(handler))).collect();
    let app = build_router_with_handlers_and_config(routes, config, Vec::new()).expect("router builds");
    TestClient::from_router(app).expect("test client builds")
}

async fn post(client: &TestClient, body: String) -> ResponseSnapshot {
    post_with_headers(client, body, &[("content-type", "application/json")]).await
}

async fn post_with_headers(client: &TestClient, body: String, headers: &[(&str, &str)]) -> ResponseSnapshot {
    let headers = headers
        .iter()
        .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
        .collect();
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

    for (body, status, code) in [
        ("{not json", 400, "bad_request"),
        (r#"{"variables": {}}"#, 422, "validation_error"),
        (
            r#"{"query": "{ version }", "variables": "id=1"}"#,
            422,
            "validation_error",
        ),
        (r#"[{"query": "{ version }"}]"#, 422, "validation_error"),
    ] {
        let problem = assert_problem(&post(&server.client, body.to_string()).await, status);
        assert_eq!(problem["code"], code, "body: {body}");
    }
    assert_eq!(server.resolver_calls(), 0);
}

#[tokio::test]
async fn body_that_is_not_json_is_unsupported() {
    let server = Server::with_defaults();
    let body = json!({ "query": "{ version }" }).to_string();

    for headers in [&[("content-type", "text/plain")] as &[_], &[]] {
        let problem = assert_problem(&post_with_headers(&server.client, body.clone(), headers).await, 415);
        assert_eq!(problem["code"], "unsupported_media_type", "{headers:?}");
    }
    assert_eq!(server.resolver_calls(), 0);
}

/// A request whose body has at least `padding` bytes, in a variable that the query does not use.
fn padded_request(padding: usize) -> String {
    json!({ "query": "{ version }", "variables": {"padding": "x".repeat(padding)} }).to_string()
}

#[tokio::test]
async fn request_over_the_server_limit_is_a_problem() {
    let server = Server::with_server_config(ServerConfig {
        max_body_size: Some(1024),
        ..Default::default()
    });

    let problem = assert_problem(&post(&server.client, padded_request(1024)).await, 413);
    assert_eq!(problem["code"], "payload_too_large");
    assert_eq!(server.resolver_calls(), 0);

    let body = graphql_body(&post(&server.client, padded_request(512)).await);
    assert_eq!(body, json!({"data": {"version": "1"}}));
}

/// The handler has no limit of its own: 3 MiB is over its former limit and over axum's default.
#[tokio::test]
async fn raised_server_limit_admits_a_larger_request() {
    let server = Server::with_server_config(ServerConfig {
        max_body_size: Some(4 * 1024 * 1024),
        ..Default::default()
    });

    let body = graphql_body(&post(&server.client, padded_request(3 * 1024 * 1024)).await);

    assert_eq!(body, json!({"data": {"version": "1"}}));
}

/// Without a server limit, axum's default of 2 MiB does not apply either.
#[tokio::test]
async fn server_without_a_limit_admits_a_larger_request() {
    let server = Server::with_server_config(ServerConfig {
        max_body_size: Some(0),
        ..Default::default()
    });

    let body = graphql_body(&post(&server.client, padded_request(3 * 1024 * 1024)).await);

    assert_eq!(body, json!({"data": {"version": "1"}}));
}

#[tokio::test]
async fn request_over_the_route_limit_is_a_problem() {
    let route = Route {
        body_limit: Some(64),
        ..graphql_route(Method::Post)
    };
    let server = Server::mount(GraphQLExecutor::new, vec![route], ServerConfig::default());

    assert_problem(&post(&server.client, padded_request(64)).await, 413);

    assert_eq!(server.resolver_calls(), 0);
}

#[tokio::test]
async fn query_over_get_matches_post() {
    let server = Server::with_defaults();
    let query = "query Get($id: Int!) { book(id: $id) { id title } } query Other { version }";

    let over_get = server
        .get(&[
            ("query", query),
            ("variables", r#"{"id": 42}"#),
            ("operationName", "Get"),
        ])
        .await;
    let over_post = server
        .execute_request(&json!({"query": query, "variables": {"id": 42}, "operationName": "Get"}))
        .await;

    let over_get = graphql_body(&over_get);
    assert_eq!(over_get, json!({"data": {"book": {"id": 42, "title": "Book 42"}}}));
    assert_eq!(over_get, over_post);
}

#[tokio::test]
async fn only_a_query_runs_over_get() {
    let server = Server::with_defaults();
    let mutation = r#"mutation Write { addBook(title: "Dune") { id } }"#;
    let mixed = format!("query Read {{ version }} {mutation}");

    for parameters in [
        &[("query", mutation)] as &[_],
        &[("query", mixed.as_str()), ("operationName", "Write")],
        &[("query", "subscription { events }")],
    ] {
        let response = server.get(parameters).await;
        let problem = assert_problem(&response, 405);
        assert_eq!(problem["code"], "method_not_allowed", "{parameters:?}");
        assert_eq!(response.header("allow"), Some("POST"), "{parameters:?}");
    }
    assert_eq!(server.resolver_calls(), 0);

    let response = server
        .get(&[("query", mixed.as_str()), ("operationName", "Read")])
        .await;
    assert_eq!(graphql_body(&response), json!({"data": {"version": "1"}}));
    assert_eq!(server.resolver_calls(), 1);

    let body = server.execute(mutation).await;
    assert_eq!(body, json!({"data": {"addBook": {"id": 7}}}));
}

#[tokio::test]
async fn document_errors_over_get_use_the_errors_array() {
    let server = Server::with_defaults();
    let ambiguous = r#"query Read { version } mutation Write { addBook(title: "Dune") { id } }"#;

    for query in ["{ nope }", "{ version", ambiguous] {
        let body = graphql_body(&server.get(&[("query", query)]).await);
        assert_eq!(body["errors"].as_array().map(Vec::len), Some(1), "{query}: {body}");
    }
    let body = graphql_body(&server.get(&[("query", nested_query(16).as_str())]).await);
    assert_eq!(error_code(&body), DEPTH_CODE, "{body}");
    assert_eq!(server.resolver_calls(), 0);
}

#[tokio::test]
async fn malformed_get_requests_are_problems() {
    let server = Server::with_defaults();

    for (parameters, status, code) in [
        (&[("variables", "{}")] as &[_], 422, "validation_error"),
        (&[("query", "{ version }"), ("variables", "{")], 400, "bad_request"),
        (
            &[("query", "{ version }"), ("variables", "[1]")],
            422,
            "validation_error",
        ),
        (
            &[("query", "{ version }"), ("query", "{ version }")],
            400,
            "bad_request",
        ),
    ] {
        let problem = assert_problem(&server.get(parameters).await, status);
        assert_eq!(problem["code"], code, "{parameters:?}");
    }
    assert_eq!(server.resolver_calls(), 0);
}

#[tokio::test]
async fn resolver_reads_the_request_headers_and_cookies() {
    let server = Server::with_defaults();
    let query = r#"{ header(name: "x-tenant") cookie(name: "session") }"#;
    let expected = json!({"data": {"header": "acme", "cookie": "s-1"}});

    let headers = [
        ("content-type", "application/json"),
        ("x-tenant", "acme"),
        ("cookie", "session=s-1"),
    ];
    let over_post = post_with_headers(&server.client, json!({ "query": query }).to_string(), &headers).await;
    assert_eq!(graphql_body(&over_post), expected);

    let headers = headers[1..]
        .iter()
        .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
        .collect();
    let parameters = vec![("query".to_string(), query.to_string())];
    let over_get = server
        .client
        .get("/graphql", Some(parameters), Some(headers))
        .await
        .expect("server responds");
    assert_eq!(graphql_body(&over_get), expected);
}

#[tokio::test]
async fn resolver_reads_the_verified_claims() {
    let query = json!({ "query": "{ subject }" }).to_string();
    let server = Server::with_server_config(ServerConfig {
        jwt_auth: Some(
            JwtConfig::from_secret(JWT_SECRET)
                .with_audience(["https://api.example.com"])
                .with_issuer("https://auth.example.com"),
        ),
        ..Default::default()
    });
    let authorization = format!("Bearer {JWT_TOKEN}");
    let headers = [
        ("content-type", "application/json"),
        ("authorization", authorization.as_str()),
    ];

    let response = post_with_headers(&server.client, query.clone(), &headers).await;
    assert_eq!(graphql_body(&response), json!({"data": {"subject": "user123"}}));

    // ~keep A server without JWT authentication does not verify the token, so it has no claims.
    let response = post_with_headers(&Server::with_defaults().client, query, &headers).await;
    assert_eq!(graphql_body(&response), json!({"data": {"subject": null}}));
}

#[tokio::test]
async fn resolver_reads_the_dependencies_of_the_route() {
    let route = Route {
        handler_dependencies: vec!["region".to_string()],
        ..graphql_route(Method::Post)
    };
    let server_config = ServerConfig::builder()
        .provide_value("region", "eu-west".to_string())
        .provide_value("undeclared", "hidden".to_string())
        .build()
        .expect("config builds");
    let server = Server::mount(GraphQLExecutor::new, vec![route], server_config);

    let body = server
        .execute(r#"{ region: dependency(name: "region") undeclared: dependency(name: "undeclared") }"#)
        .await;

    assert_eq!(body, json!({"data": {"region": "eu-west", "undeclared": null}}));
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
async fn sdl_route_enforces_the_same_rules() {
    let schema = build_dynamic_schema(
        "type Query { node: Node version: String } type Node { child: Node name: String }",
        json!({}),
        &DynamicSchemaConfig::default(),
    )
    .expect("schema builds");
    let handler: Arc<dyn Handler> = Arc::new(DynamicGraphQLHandler::new(schema));
    let server_config = ServerConfig {
        max_body_size: Some(128 * 1024),
        ..Default::default()
    };
    let client = client_for(&handler, graphql_routes(), server_config);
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

    assert_problem(&post(&client, padded_request(128 * 1024)).await, 413);
}

/// A handler of an application that fails with one GraphQL error.
struct Failing(GraphQLError);

impl Handler for Failing {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { self.0.clone().into_handler_result() })
    }
}

#[tokio::test]
async fn a_rate_limit_error_answers_429_with_its_wait_time() {
    let error = GraphQLError::RateLimitExceeded {
        message: "100 requests per minute".to_string(),
        retry_after: Some(Duration::from_secs(30)),
    };
    let handler: Arc<dyn Handler> = Arc::new(Failing(error.clone()));
    let client = client_for(&handler, graphql_routes(), ServerConfig::default());

    let response = post(&client, json!({ "query": "{ version }" }).to_string()).await;

    let mut problem = assert_problem(&response, 429);
    assert_eq!(response.header("retry-after"), Some("30"));
    let failure = error.into_handler_result().expect_err("a failure of the request");
    let expected = serde_json::to_value(failure.to_problem()).expect("a problem serializes");
    problem
        .as_object_mut()
        .expect("a problem is an object")
        .remove("request_id");
    assert_eq!(problem, expected);
}
