//! The schemas that `fixtures/graphql_schema.json` selects with `schema_type`, and the run of every case in it.
//!
//! The schemas exist for the fixtures only. GraphQL has no binding surface, so the cases run here against
//! the built-in server's router and the generated suites of the bindings skip them. ~keep

use std::path::Path;
use std::sync::Arc;

use async_graphql::{EmptyMutation, EmptySubscription, Object, ObjectType, Schema, SimpleObject};
use axum::http::Method;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use spikard_graphql::{GraphQLExecutor, GraphQLHandler, SchemaConfig};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::testing::{ResponseSnapshot, TestClient};
use spikard_http::{Handler, Route, RouteMetadata, SchemaRegistry, ServerConfig};

use crate::middleware::MIDDLEWARE;

/// Number of cases in the fixture file. Change it together with the file.
const EXPECTED_CASES: usize = 17;

const ENDPOINT: &str = "/graphql";

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("unknown GraphQL schema_type `{0}`")]
struct UnknownSchemaType(String);

#[derive(SimpleObject)]
struct User {
    id: String,
    name: String,
    email: String,
    posts: Vec<Post>,
}

#[derive(SimpleObject)]
struct Post {
    id: String,
    title: String,
    comments: Vec<Comment>,
}

#[derive(SimpleObject)]
struct Comment {
    id: String,
    text: String,
}

struct Query;

#[Object]
impl Query {
    /// The seeded user, or nothing when `id` names another one.
    async fn user(&self, id: Option<String>) -> Option<User> {
        id.is_none_or(|id| id == "1").then(|| User {
            id: "1".to_owned(),
            name: "Test User".to_owned(),
            email: "test@example.com".to_owned(),
            posts: vec![Post {
                id: "1".to_owned(),
                title: "First Post".to_owned(),
                comments: vec![Comment {
                    id: "1".to_owned(),
                    text: "Great post!".to_owned(),
                }],
            }],
        })
    }
}

struct Mutation;

#[Object]
impl Mutation {
    async fn create_user(&self, name: String, age: Option<i32>) -> async_graphql::Result<User> {
        if age.is_some_and(|age| age < 0) {
            return Err(async_graphql::Error::new("age must not be negative"));
        }
        Ok(User {
            id: "2".to_owned(),
            name,
            email: String::new(),
            posts: Vec::new(),
        })
    }
}

fn handler_for(schema_type: &str, config: &SchemaConfig) -> Result<Arc<dyn Handler>, UnknownSchemaType> {
    match schema_type {
        "query_only" => Ok(serve(EmptyMutation, config)),
        // The HTTP route runs no subscriptions, so `full` has an empty subscription root. ~keep
        "query_mutation" | "full" => Ok(serve(Mutation, config)),
        other => Err(UnknownSchemaType(other.to_owned())),
    }
}

fn serve<M: ObjectType + Send + Sync + 'static>(mutation: M, config: &SchemaConfig) -> Arc<dyn Handler> {
    let builder = Schema::build(Query, mutation, EmptySubscription);
    Arc::new(GraphQLHandler::new(Arc::new(GraphQLExecutor::with_config(
        builder, config,
    ))))
}

fn client(metadata: RouteMetadata, handler: Arc<dyn Handler>) -> TestClient {
    let route = Route::from_metadata(metadata, &SchemaRegistry::new()).expect("route builds");
    let router = build_router_with_handlers_and_config(vec![(route, handler)], ServerConfig::default(), Vec::new())
        .expect("router builds");
    TestClient::from_router(router).expect("test client builds")
}

fn schema_client(schema_type: &str, config: &SchemaConfig) -> TestClient {
    let metadata = RouteMetadata {
        method: "POST".to_owned(),
        path: ENDPOINT.to_owned(),
        handler_name: schema_type.to_owned(),
        ..Default::default()
    };
    client(
        metadata,
        handler_for(schema_type, config).expect("schema type is known"),
    )
}

/// Schema settings of a fixture's `graphql` block. Settings it leaves out keep the defaults.
fn schema_config(id: &str, graphql: &Value) -> SchemaConfig {
    let limit = |key: &str| {
        graphql.get(key).map(|value| {
            let value = value.as_u64().unwrap_or_else(|| panic!("{id}: `{key}` is no number"));
            usize::try_from(value).expect("limit fits usize")
        })
    };
    let mut config = SchemaConfig::default();
    if let Some(enabled) = graphql.get("introspection") {
        config.set_introspection_enabled(enabled.as_bool().expect("`introspection` is a boolean"));
    }
    if let Some(value) = limit("complexity_limit") {
        config.set_complexity_limit(value);
    }
    if let Some(value) = limit("depth_limit") {
        config.set_depth_limit(value);
    }
    config
}

fn parse<T: DeserializeOwned>(id: &str, value: Option<&Value>) -> Option<T> {
    value.map(|value| serde_json::from_value(value.clone()).unwrap_or_else(|error| panic!("{id}: {error}")))
}

/// A `rate_limit` block without the settings that only drive the test client.
fn server_rate_limit(block: &Value) -> Value {
    let spec = MIDDLEWARE
        .iter()
        .find(|spec| spec.name == "rate_limit")
        .expect("the vocabulary has rate limits");
    let mut block = block.clone();
    if let Some(settings) = block.as_object_mut() {
        settings.retain(|name, _| !spec.client_settings.contains(&name.as_str()));
    }
    block
}

fn fixture_client(id: &str, handler: &Value) -> TestClient {
    let middleware = &handler["middleware"];
    let graphql = &middleware["graphql"];
    let path = graphql.get("endpoint").unwrap_or(&handler["route"]);
    let parameters = parse(id, handler.get("parameters")).unwrap_or_default();
    let metadata = RouteMetadata {
        method: handler["method"].as_str().expect("route method").to_owned(),
        path: path.as_str().expect("route path").to_owned(),
        handler_name: id.to_owned(),
        request_schema: handler.get("body_schema").cloned(),
        parameter_schema: crate::harness::params_schema(&parameters),
        rate_limit: parse(id, middleware.get("rate_limit").map(server_rate_limit).as_ref()),
        jwt_auth: parse(id, middleware.get("jwt_auth")),
        authorization: parse(id, middleware.get("authorization")),
        ..Default::default()
    };
    let schema_type = graphql
        .get("schema_type")
        .map_or("query_only", |name| name.as_str().expect("`schema_type` is a string"));
    let handler = handler_for(schema_type, &schema_config(id, graphql)).unwrap_or_else(|error| panic!("{id}: {error}"));
    client(metadata, handler)
}

async fn send(id: &str, client: &TestClient, request: &Value) -> ResponseSnapshot {
    let headers = request["headers"].as_object().into_iter().flatten();
    client
        .request_raw(
            Method::from_bytes(request["method"].as_str().expect("request method").as_bytes()).expect("HTTP method"),
            request["path"].as_str().expect("request path"),
            request["body"].to_string().into(),
            None,
            Some(
                headers
                    .map(|(name, value)| (name.clone(), value.as_str().expect("header value").to_owned()))
                    .collect(),
            ),
        )
        .await
        .unwrap_or_else(|error| panic!("{id}: {error}"))
}

fn assert_expected(id: &str, response: &ResponseSnapshot, expected: &Value) {
    let text = String::from_utf8_lossy(&response.body);
    assert_eq!(json!(response.status), expected["status_code"], "{id}: {text}");
    if let Some(body) = expected.get("body") {
        let actual: Value = response.json().unwrap_or_else(|error| panic!("{id}: {error}: {text}"));
        assert_eq!(&actual, body, "{id}");
    }
    for (name, value) in expected["headers"].as_object().into_iter().flatten() {
        let actual = response.header(name);
        match value.as_str().expect("header value") {
            "<<absent>>" => assert_eq!(actual, None, "{id}: {name}"),
            "<<present>>" => assert!(actual.is_some(), "{id}: {name}"),
            exact => assert_eq!(actual, Some(exact), "{id}: {name}"),
        }
    }
}

#[tokio::test]
async fn every_graphql_schema_fixture_passes() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/graphql_schema.json");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let fixtures: Vec<Value> = serde_json::from_str(&text).expect("fixture file is a JSON array");

    let mut executed = 0_usize;
    for fixture in &fixtures {
        let id = fixture["id"].as_str().expect("fixture id");
        let http = &fixture["http"];
        let client = fixture_client(id, &http["handler"]);

        let limit = &http["handler"]["middleware"]["rate_limit"];
        for _ in 0..limit["warmup_requests"].as_u64().unwrap_or_default() {
            let warmup = send(id, &client, &http["request"]).await;
            assert_eq!(json!(warmup.status), limit["warmup_expect_status"], "{id}: warm-up");
        }
        let response = send(id, &client, &http["request"]).await;
        assert_expected(id, &response, &http["expected_response"]);
        executed += 1;
    }

    assert_eq!(executed, EXPECTED_CASES);
}

/// A depth limit above async-graphql's own recursion cap of 32 takes effect for every schema.
#[tokio::test]
async fn raised_depth_limit_admits_queries_past_the_default_recursion_cap() {
    let mut config = SchemaConfig::development();
    config.set_depth_limit(40);
    // The nested `ofType` chain is the only recursive type these schemas have. ~keep
    let query = |depth: usize| {
        let nested = depth - 2;
        format!(
            r#"{{ __type(name: "Query") {}{{ name {}}}"#,
            "{ ofType ".repeat(nested),
            "} ".repeat(nested + 1)
        )
    };

    for schema_type in ["query_only", "query_mutation", "full"] {
        let client = schema_client(schema_type, &config);
        let execute = async |depth| -> Value {
            let response = client.graphql(&query(depth), None, None).await.expect("POST /graphql");
            assert_eq!(response.status, 200, "{schema_type}");
            response.json().expect("JSON body")
        };

        assert_eq!(
            execute(40).await,
            json!({"data": {"__type": {"ofType": null}}}),
            "{schema_type}"
        );
        let rejected = execute(41).await;
        assert_eq!(
            rejected["errors"][0]["extensions"]["code"], "GRAPHQL_DEPTH_LIMIT_EXCEEDED",
            "{schema_type}: {rejected}"
        );
    }
}

#[test]
fn unknown_schema_type_is_rejected() {
    let error = handler_for("invalid", &SchemaConfig::default()).err();
    assert_eq!(error, Some(UnknownSchemaType("invalid".to_owned())));
}
