//! Property tests for request parsing: what a client encodes is what the handler receives.
//!
//! Each property goes through the router, so it covers the parser the server runs for that route.

#[path = "common/problems.rs"]
mod problems;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use proptest::prelude::*;
use serde_json::{Value, json};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::testing::{MultipartFilePart, build_multipart_body};
use spikard_http::{
    Handler, HandlerResult, HttpResponse, Method, ParameterValidator, RequestData, Route, ServerConfig,
};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;
use url::form_urlencoded;

const ANY_TEXT: &str = r"(?s).{0,16}";
/// The characters RFC 6265 allows in a cookie value.
const COOKIE_VALUE: &str = r"[\x21\x23-\x2B\x2D-\x3A\x3C-\x5B\x5D-\x7E]{0,16}";

/// Keeps the request data it is given.
#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Option<RequestData>>>);

impl Handler for Capture {
    fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        *self.0.lock().expect("capture lock") = Some(request_data);
        Box::pin(async { Ok(HttpResponse::new(StatusCode::OK)) })
    }
}

/// `POST /form` declares file parameters, so its form values are typed; `POST /plain` declares nothing.
fn routes() -> Vec<Route> {
    let route = |method, path: &str| Route {
        method,
        path: path.to_string(),
        handler_name: "capture".to_string(),
        ..Default::default()
    };
    let mut query = route(Method::Get, "/query");
    // The raw query pairs are collected only for a route with a parameter validator.
    query.parameter_validator =
        Some(ParameterValidator::new(json!({"type": "object", "properties": {}})).expect("schema compiles"));
    let mut form = route(Method::Post, "/form");
    form.file_params = Some(json!({}));
    vec![query, form, route(Method::Post, "/plain")]
}

/// Send the request and return what the handler received, or the status when no handler ran.
fn receive(request: Request<Body>) -> Result<RequestData, StatusCode> {
    let capture = Capture::default();
    let handlers = routes()
        .into_iter()
        .map(|route| (route, Arc::new(capture.clone()) as Arc<dyn Handler>))
        .collect();
    let app = problems::checked(
        build_router_with_handlers_and_config(handlers, ServerConfig::default(), Vec::new()).expect("router builds"),
    );
    let response = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime starts")
        .block_on(app.oneshot(request))
        .expect("router is infallible");
    let received = capture.0.lock().expect("capture lock").take();
    received.ok_or_else(|| response.status())
}

fn post(path: &str, content_type: &str, body: Vec<u8>) -> Request<Body> {
    Request::post(path)
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body))
        .expect("request builds")
}

fn encode_form<'a>(pairs: impl IntoIterator<Item = (&'a String, &'a String)>) -> String {
    form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs)
        .finish()
}

/// The bytes of an uploaded file, from the object the server builds for it.
fn file_bytes(file: &Value) -> Vec<u8> {
    let content = file["content"].as_str().expect("content is a string");
    if file.get("content_encoding").is_some() {
        STANDARD.decode(content).expect("content is base64")
    } else {
        content.as_bytes().to_vec()
    }
}

proptest! {
    #[test]
    fn query_pairs_round_trip(pairs in prop::collection::vec((ANY_TEXT, ANY_TEXT), 0..8)) {
        let query = encode_form(pairs.iter().map(|(key, value)| (key, value)));
        let request = Request::get(format!("/query?{query}")).body(Body::empty()).expect("request builds");
        let received = receive(request).expect("handler runs");

        let mut expected: BTreeMap<&String, Vec<&String>> = BTreeMap::new();
        for (key, value) in &pairs {
            expected.entry(key).or_default().push(value);
        }
        prop_assert_eq!(json!(received.raw_query()), json!(expected));

        let parsed = received.query().as_object().expect("query parameters are an object");
        let mut keys: Vec<_> = parsed.keys().collect();
        keys.sort();
        prop_assert_eq!(keys, expected.into_keys().collect::<Vec<_>>());
    }

    #[test]
    fn cookies_round_trip(cookies in prop::collection::btree_map("[a-zA-Z0-9_-]{1,12}", COOKIE_VALUE, 1..6)) {
        let pairs: Vec<_> = cookies.iter().map(|(name, value)| format!("{name}={value}")).collect();
        let request = Request::get("/query")
            .header(header::COOKIE, pairs.join("; "))
            .body(Body::empty())
            .expect("request builds");
        let received = receive(request).expect("handler runs");
        prop_assert_eq!(json!(received.cookies()), json!(cookies));
    }

    // The leading letter keeps a value from being read as a number, a boolean or null.
    #[test]
    fn form_fields_round_trip(fields in prop::collection::btree_map("[a-z]{1,8}", r"(?s)v.{0,16}", 1..6)) {
        let body = encode_form(&fields).into_bytes();
        let received = receive(post("/form", "application/x-www-form-urlencoded", body)).expect("handler runs");
        prop_assert_eq!(received.json(), Ok(&json!(fields)));
    }

    #[test]
    fn uploaded_files_round_trip(
        files in prop::collection::btree_map(
            "[a-z]{1,8}",
            ("[a-z]{1,8}[.]bin", prop::collection::vec(any::<u8>(), 0..256)),
            1..4,
        ),
        path in prop::sample::select(vec!["/form", "/plain"]),
    ) {
        let parts: Vec<_> = files
            .iter()
            .map(|(field_name, (filename, content))| MultipartFilePart {
                field_name: field_name.clone(),
                filename: filename.clone(),
                content_type: None,
                content: content.clone(),
            })
            .collect();
        let (body, boundary) = build_multipart_body(&[], &parts);
        let content_type = format!("multipart/form-data; boundary={boundary}");
        let received = receive(post(path, &content_type, body)).expect("handler runs");

        let parsed = received.json().expect("the parsed parts are JSON");
        prop_assert_eq!(parsed.as_object().map(serde_json::Map::len), Some(files.len()));
        for (field_name, (filename, content)) in &files {
            let file = &parsed[field_name];
            prop_assert_eq!(&file["filename"], &json!(filename));
            prop_assert_eq!(&file["size"], &json!(content.len()));
            prop_assert_eq!(&file_bytes(file), content);
        }
    }
}
