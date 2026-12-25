//! Serves a user-defined GraphQL schema through `App::route`.

// ~keep async-graphql requires every resolver to be `async` and to take `&self`.
#![allow(clippy::unused_async, clippy::unused_async_trait_impl, clippy::unused_self)]

use std::sync::Arc;

use async_graphql::{EmptyMutation, EmptySubscription, Object, Schema};
use serde_json::{Value, json};
use spikard::testing::{TestClient, test_client_from_app};
use spikard::{App, Handler, get, post};
use spikard_graphql::{GraphQLExecutor, GraphQLHandler};

struct Query;

#[Object]
impl Query {
    async fn hello(&self) -> &'static str {
        "Hello, World!"
    }
}

fn client() -> TestClient {
    let builder = Schema::build(Query, EmptyMutation, EmptySubscription);
    let handler: Arc<dyn Handler> = Arc::new(GraphQLHandler::new(Arc::new(GraphQLExecutor::new(builder))));

    let mut app = App::new();
    app.route(post("/graphql"), Arc::clone(&handler)).expect("POST route");
    app.route(get("/graphql"), handler).expect("GET route");
    test_client_from_app(app).expect("test client")
}

#[tokio::test]
async fn post_runs_a_query() {
    let response = client().graphql("{ hello }", None, None).await.expect("POST /graphql");

    assert_eq!(response.status, 200);
    let body: Value = response.json().expect("JSON body");
    assert_eq!(body, json!({"data": {"hello": "Hello, World!"}}));
}

#[tokio::test]
async fn get_runs_a_query_without_a_body() {
    let query = vec![("query".to_string(), "{ hello }".to_string())];
    let response = client().get("/graphql", Some(query), None).await.expect("GET /graphql");

    assert_eq!(response.status, 200);
    let body: Value = response.json().expect("JSON body");
    assert_eq!(body, json!({"data": {"hello": "Hello, World!"}}));
}
