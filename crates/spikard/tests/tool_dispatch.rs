//! The arguments of a tool call reach the handler as the same values as those of the equivalent HTTP request.

use axum::http::StatusCode;
use serde_json::{Value, json};
use spikard::{App, Body, HttpResponse, Request, RequestContext, Route, RouteMetadata, ToolInfo, post};
use spikard_core::{RouteTool, SchemaRegistry, ToolRequest};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

const PATH: &str = "/users/{id}/files/{name}";

/// What a handler reads of the parts that a tool call can set.
#[derive(Debug, Clone, PartialEq)]
struct Received {
    path: BTreeMap<String, String>,
    query: BTreeMap<String, Vec<String>>,
    headers: BTreeMap<String, String>,
    validated: Option<Value>,
    body: Value,
}

fn parameter_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": { "type": "integer", "source": "path" },
            "name": { "type": "string", "source": "path" },
            "limit": { "type": "integer", "source": "query" },
            "ratio": { "type": "number", "source": "query" },
            "fresh": { "type": "boolean", "source": "query" },
            "tag": { "type": "array", "items": { "type": "string" }, "source": "query" },
            "x_token": { "type": "string", "source": "header" },
        },
        "required": ["id", "name"],
    })
}

fn body_schema() -> Value {
    json!({
        "type": "object",
        "properties": { "id": { "type": "string" }, "items": { "type": "array" } },
        "required": ["id"],
    })
}

fn tool(is_flat: bool) -> RouteTool {
    let metadata = RouteMetadata {
        method: "POST".to_string(),
        path: PATH.to_string(),
        parameter_schema: Some(parameter_schema()),
        // A flattened input cannot have the name `id` in the path and in the body. ~keep
        request_schema: (!is_flat).then(body_schema),
        ..RouteMetadata::default()
    };
    let route = Route::from_metadata(metadata, &SchemaRegistry::new()).expect("valid route");
    let info = ToolInfo::new("store_file", "Store a file of a user.").flatten_input(is_flat);
    RouteTool::from_route(&route, &info, &[], &[]).expect("the route has a tool form")
}

/// Percent-encode every byte outside the unreserved set.
fn encode(text: &str) -> String {
    let mut encoded = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            write!(encoded, "%{byte:02X}").expect("writing to a string cannot fail");
        }
    }
    encoded
}

/// The HTTP request that a mapped tool call stands for.
fn http_request(call: ToolRequest) -> Request<Body> {
    let mut uri = PATH.to_string();
    for (name, value) in &call.path_params {
        uri = uri.replace(&format!("{{{name}}}"), &encode(value));
    }
    for (index, (name, value)) in call.query.iter().enumerate() {
        uri.push(if index == 0 { '?' } else { '&' });
        uri.push_str(&encode(name));
        uri.push('=');
        uri.push_str(&encode(value));
    }
    let mut request = Request::post(uri);
    for (name, value) in &call.headers {
        request = request.header(name, value);
    }
    match call.body {
        Some(body) => request
            .header("content-type", "application/json")
            .body(Body::from(body.to_string())),
        None => request.body(Body::empty()),
    }
    .expect("the parts form a request")
}

/// Send `request` to an application with the route of [`tool`] and return what its handler read.
async fn send(request: Request<Body>, has_body: bool) -> Received {
    let received = Arc::new(Mutex::new(None));
    let sink = Arc::clone(&received);
    let mut route = post(PATH).params_schema_json(parameter_schema());
    if has_body {
        route = route.request_schema_json(body_schema());
    }
    let mut app = App::new();
    app.route(route, move |ctx: RequestContext| {
        let sink = Arc::clone(&sink);
        async move {
            let data = ctx.data();
            let header = |name: &str| Some((name.to_string(), data.headers().get(name)?.to_str().ok()?.to_string()));
            *sink.lock().expect("not poisoned") = Some(Received {
                path: data.path_params().clone().into_iter().collect(),
                query: data.raw_query().clone().into_iter().collect(),
                headers: header("x-token").into_iter().collect(),
                validated: data.validated_params().cloned(),
                body: if has_body {
                    data.json().expect("a JSON body").clone()
                } else {
                    Value::Null
                },
            });
            Ok(HttpResponse::new(StatusCode::OK))
        }
    })
    .expect("the route is valid");

    let response = app
        .into_router()
        .expect("the router builds")
        .oneshot(request)
        .await
        .expect("the router answers");
    assert_eq!(response.status(), StatusCode::OK);
    let received = received.lock().expect("not poisoned").take();
    received.expect("the handler ran")
}

#[tokio::test]
async fn the_arguments_of_a_call_reach_the_handler_like_the_parts_of_an_http_request() {
    // The query string and the path are written by hand, with the encodings that an HTTP client can choose. ~keep
    let uri = "/users/7/files/a%2Fb%20%C3%A9?limit=5&ratio=0.5&fresh=true&tag=x+y&tag=%26%3D";
    let body = json!({ "id": "body-id", "items": [1, { "a": null }, "\u{e9}"] });
    let parts = json!({
        "path": { "id": 7, "name": "a/b \u{e9}" },
        "query": { "limit": 5.0, "ratio": 0.5, "fresh": true, "tag": ["x y", "&="] },
        "headers": { "x_token": "a b" },
        "body": body,
    });
    let flat = json!({
        "id": 7, "name": "a/b \u{e9}", "limit": 5, "ratio": 0.5, "fresh": true, "tag": ["x y", "&="], "x_token": "a b",
    });

    for (arguments, is_flat) in [(parts, false), (flat, true)] {
        let has_body = !is_flat;
        let http = Request::post(uri).header("x-token", "a b");
        let http = if has_body {
            http.header("content-type", "application/json")
                .body(Body::from(body.to_string()))
        } else {
            http.body(Body::empty())
        };
        let expected = send(http.expect("a valid request"), has_body).await;
        assert_eq!(
            expected.path.get("name").map(String::as_str),
            Some("a/b \u{e9}"),
            "the comparison has decoded values"
        );
        assert_eq!(expected.query["tag"], ["x y", "&="]);

        let call = tool(is_flat)
            .map_arguments(Some(arguments))
            .expect("every argument fits a request");
        assert_eq!(
            send(http_request(call), has_body).await,
            expected,
            "flat input: {is_flat}"
        );
    }
}
