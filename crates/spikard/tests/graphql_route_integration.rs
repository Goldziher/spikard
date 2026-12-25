//! Integration tests for `App::register_graphql_route`.
//!
//! Exercises the built-in async-graphql test schemas end to end via an
//! in-process HTTP client, asserting the exact response bodies expected by
//! `fixtures/graphql_schema.json`.

use spikard::testing::test_client_from_app;
use spikard::{App, Method, SchemaConfig};

async fn post_graphql(app: App, query: &str) -> serde_json::Value {
    let client = test_client_from_app(app).expect("test client from app");
    let snapshot = client.graphql(query, None, None).await.expect("POST /graphql");
    assert_eq!(snapshot.status, 200);
    snapshot.json().expect("parse json body")
}

#[tokio::test]
async fn test_query_only_schema_returns_seeded_user() {
    let mut app = App::new();
    app.register_graphql_route("/graphql", Method::Post, "query_only", &SchemaConfig::default())
        .expect("register graphql route");

    let body = post_graphql(app, "{ user { id name } }").await;

    assert_eq!(
        body,
        serde_json::json!({
            "data": {
                "user": {
                    "id": "1",
                    "name": "Test User"
                }
            }
        })
    );
}

#[tokio::test]
async fn test_query_mutation_schema_creates_user() {
    let mut app = App::new();
    app.register_graphql_route("/graphql", Method::Post, "query_mutation", &SchemaConfig::default())
        .expect("register graphql route");

    let body = post_graphql(app, r#"mutation { createUser(name: "New") { id name } }"#).await;

    assert_eq!(
        body,
        serde_json::json!({
            "data": {
                "createUser": {
                    "id": "2",
                    "name": "New"
                }
            }
        })
    );
}

#[tokio::test]
async fn test_full_schema_returns_typename() {
    let mut app = App::new();
    app.register_graphql_route("/graphql", Method::Post, "full", &SchemaConfig::default())
        .expect("register graphql route");

    let body = post_graphql(app, "{ __typename }").await;

    assert_eq!(
        body,
        serde_json::json!({
            "data": {
                "__typename": "Query"
            }
        })
    );
}

#[tokio::test]
async fn test_introspection_disabled_rejects_schema_query() {
    let mut app = App::new();
    let mut config = SchemaConfig::default();
    config.set_introspection_enabled(false);
    app.register_graphql_route("/graphql", Method::Post, "query_only", &config)
        .expect("register graphql route");

    let body = post_graphql(app, "{ __schema { types { name } } }").await;

    assert_eq!(
        body,
        serde_json::json!({
            "errors": [
                {
                    "message": "GraphQL introspection is disabled",
                    "extensions": {
                        "code": "GRAPHQL_INTROSPECTION_DISABLED",
                        "status": 200,
                        "type": "https://goldziher.github.io/spikard/errors/introspection-disabled"
                    }
                }
            ]
        })
    );
}

#[tokio::test]
async fn test_depth_limit_exceeded_rejects_deep_query() {
    let mut app = App::new();
    let mut config = SchemaConfig::default();
    config.set_depth_limit(3);
    app.register_graphql_route("/graphql", Method::Post, "query_only", &config)
        .expect("register graphql route");

    let body = post_graphql(app, "{ user { posts { comments { id } } } }").await;

    assert_eq!(
        body,
        serde_json::json!({
            "errors": [
                {
                    "message": "Query depth limit exceeded",
                    "extensions": {
                        "code": "GRAPHQL_DEPTH_LIMIT_EXCEEDED",
                        "status": 200,
                        "type": "https://goldziher.github.io/spikard/errors/depth-limit-exceeded"
                    }
                }
            ]
        })
    );
}

/// A depth limit above async-graphql's own recursion cap of 32 takes effect for every built-in schema.
#[tokio::test]
async fn test_raised_depth_limit_admits_queries_past_the_default_recursion_cap() {
    let mut config = SchemaConfig::development();
    config.set_depth_limit(40);
    // The nested `ofType` chain is the only recursive type the built-in schemas have.
    let query = |depth: usize| {
        let nested = depth - 2;
        format!(
            r#"{{ __type(name: "Query") {}{{ name {}}}"#,
            "{ ofType ".repeat(nested),
            "} ".repeat(nested + 1)
        )
    };

    for schema_type in ["query_only", "query_mutation", "full"] {
        let app = || {
            let mut app = App::new();
            app.register_graphql_route("/graphql", Method::Post, schema_type, &config)
                .expect("register graphql route");
            app
        };

        let body = post_graphql(app(), &query(40)).await;
        assert_eq!(
            body,
            serde_json::json!({"data": {"__type": {"ofType": null}}}),
            "{schema_type}"
        );
        let body = post_graphql(app(), &query(41)).await;
        assert_eq!(
            body["errors"][0]["extensions"]["code"], "GRAPHQL_DEPTH_LIMIT_EXCEEDED",
            "{schema_type}: {body}"
        );
    }
}

#[tokio::test]
async fn test_complexity_limit_exceeded_rejects_expensive_query() {
    let mut app = App::new();
    let mut config = SchemaConfig::default();
    config.set_complexity_limit(1);
    app.register_graphql_route("/graphql", Method::Post, "query_only", &config)
        .expect("register graphql route");

    let body = post_graphql(
        app,
        "{ user { id name email posts { id title comments { id text } } } }",
    )
    .await;

    assert_eq!(
        body,
        serde_json::json!({
            "errors": [
                {
                    "message": "Query complexity limit exceeded",
                    "extensions": {
                        "code": "GRAPHQL_COMPLEXITY_LIMIT_EXCEEDED",
                        "status": 200,
                        "type": "https://goldziher.github.io/spikard/errors/complexity-limit-exceeded"
                    }
                }
            ]
        })
    );
}

#[tokio::test]
async fn test_unknown_schema_type_is_rejected() {
    let mut app = App::new();
    let result = app.register_graphql_route("/graphql", Method::Post, "invalid", &SchemaConfig::default());

    assert!(result.is_err());
}
