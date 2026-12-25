//! Every placeholder of a route path is a validated, documented parameter, with or without a type.

use serde_json::{Value, json};
use spikard::testing::{TestClient, test_client_from_app};
use spikard::{App, HttpResponse, OpenApiConfig, RequestContext, ServerConfig, get};

/// An application whose one route returns its validated parameters and has no parameter schema.
fn client() -> TestClient {
    let config = ServerConfig {
        openapi: Some(OpenApiConfig {
            enabled: true,
            ..OpenApiConfig::default()
        }),
        ..ServerConfig::default()
    };
    let mut app = App::new().config(config);
    app.route(get("/users/{id}/files/{*rest}"), |ctx: RequestContext| async move {
        let params = ctx.data().validated_params().cloned();
        Ok(HttpResponse::json(params.unwrap_or(Value::Null)))
    })
    .expect("the route is valid");
    test_client_from_app(app).expect("test client")
}

#[tokio::test]
async fn a_placeholder_without_a_type_is_a_validated_string() {
    let response = client()
        .get("/users/7/files/a/b.txt", None, None)
        .await
        .expect("GET a file");

    assert_eq!(response.status, 200);
    assert_eq!(
        response.json().expect("JSON body"),
        json!({ "id": "7", "rest": "a/b.txt" })
    );
}

#[tokio::test]
async fn the_openapi_document_lists_a_placeholder_without_a_type_as_a_path_parameter() {
    let response = client()
        .get("/openapi.json", None, None)
        .await
        .expect("GET the document");

    assert_eq!(response.status, 200);
    let document = response.json().expect("JSON body");
    let parameters = document["paths"]["/users/{id}/files/{*rest}"]["get"]["parameters"]
        .as_array()
        .expect("the operation has parameters");
    let listed: Vec<Value> = parameters
        .iter()
        .map(|parameter| json!([parameter["name"], parameter["in"], parameter["required"]]))
        .collect();
    assert_eq!(listed, [json!(["id", "path", true]), json!(["rest", "path", true])]);
}
