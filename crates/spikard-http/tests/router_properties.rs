//! Property tests for routing: a registered path matches what it should and nothing else.

#[path = "common/problems.rs"]
mod problems;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use proptest::prelude::*;
use serde_json::{Value, json};
use spikard_core::type_hints::auto_generate_parameter_schema;
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    Handler, HandlerResult, HttpResponse, Method, ParameterValidator, RequestData, Route, ServerConfig,
};
use std::fmt::Write as _;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tower::ServiceExt;

/// Answers with its own position in the route table and the path parameters it was given.
struct Identify(usize);

impl Handler for Identify {
    fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        let answer = json!({"route": self.0, "params": request_data.path_params()});
        Box::pin(async move { Ok(HttpResponse::json(answer)) })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Segment {
    Literal(&'static str),
    Param,
}

/// Literals that are prefixes of one another, the case a radix-tree router can get wrong.
fn any_pattern() -> impl Strategy<Value = Vec<Segment>> {
    let segment = prop_oneof![
        3 => prop::sample::select(vec!["a", "b", "ab", "abc"]).prop_map(Segment::Literal),
        1 => Just(Segment::Param),
    ];
    prop::collection::vec(segment, 0..4)
}

fn pattern_path(pattern: &[Segment]) -> String {
    let segments: Vec<String> = pattern
        .iter()
        .enumerate()
        .map(|(position, segment)| match segment {
            Segment::Literal(text) => (*text).to_string(),
            Segment::Param => format!("{{p{position}}}"),
        })
        .collect();
    format!("/{}", segments.join("/"))
}

fn matches(pattern: &[Segment], path: &[&str]) -> bool {
    pattern.len() == path.len()
        && pattern.iter().zip(path).all(|(segment, actual)| match segment {
            Segment::Literal(text) => text == actual,
            Segment::Param => true,
        })
}

/// The route that must answer `path`: of those that match, the one whose earliest segments are literal.
fn expected_route(patterns: &[Vec<Segment>], path: &[&str]) -> Option<usize> {
    (0..patterns.len())
        .filter(|&index| matches(&patterns[index], path))
        .min_by_key(|&index| {
            patterns[index]
                .iter()
                .map(|segment| *segment == Segment::Param)
                .collect::<Vec<_>>()
        })
}

fn expected_params(pattern: &[Segment], path: &[&str]) -> Value {
    pattern
        .iter()
        .zip(path)
        .enumerate()
        .filter(|(_, (segment, _))| **segment == Segment::Param)
        .map(|(position, (_, actual))| (format!("p{position}"), json!(actual)))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

fn app(routes: Vec<Route>) -> axum::Router {
    let routes = routes
        .into_iter()
        .enumerate()
        .map(|(index, route)| (route, Arc::new(Identify(index)) as Arc<dyn Handler>))
        .collect();
    problems::checked(
        build_router_with_handlers_and_config(routes, ServerConfig::default(), Vec::new()).expect("router builds"),
    )
}

fn get_route(path: String) -> Route {
    Route {
        method: Method::Get,
        path,
        handler_name: "identify".to_string(),
        ..Default::default()
    }
}

/// The status, and the body when it is JSON.
fn request(app: &axum::Router, method: &str, uri: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .body(Body::empty())
        .expect("request builds");
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime starts")
        .block_on(async {
            let response = app.clone().oneshot(request).await.expect("router is infallible");
            let status = response.status();
            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .expect("body reads");
            (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
        })
}

fn percent_encode(text: &str) -> String {
    text.bytes().fold(String::new(), |mut encoded, byte| {
        write!(encoded, "%{byte:02X}").expect("write to a string");
        encoded
    })
}

proptest! {
    #[test]
    fn a_path_reaches_the_most_literal_matching_route_and_no_other(
        patterns in prop::collection::btree_set(any_pattern(), 1..8),
        path in prop::collection::vec(prop::sample::select(vec!["a", "b", "ab", "abc", "zz"]), 0..5),
        trailing_slash in any::<bool>(),
    ) {
        let patterns: Vec<_> = patterns.into_iter().collect();
        let app = app(patterns.iter().map(|pattern| get_route(pattern_path(pattern))).collect());

        let mut uri = format!("/{}", path.join("/"));
        if trailing_slash && !path.is_empty() {
            uri.push('/');
        }
        let (get_status, answer) = request(&app, "GET", &uri);
        let (post_status, _) = request(&app, "POST", &uri);

        if let Some(index) = expected_route(&patterns, &path) {
            prop_assert_eq!(get_status, StatusCode::OK);
            prop_assert_eq!(answer, json!({"route": index, "params": expected_params(&patterns[index], &path)}));
            prop_assert_eq!(post_status, StatusCode::METHOD_NOT_ALLOWED);
        } else {
            prop_assert_eq!(get_status, StatusCode::NOT_FOUND);
            prop_assert_eq!(post_status, StatusCode::NOT_FOUND);
        }
    }

    #[test]
    #[allow(clippy::literal_string_with_formatting_args, reason = "route templates have braces")]
    fn a_path_parameter_is_the_decoded_segment(text in r"(?s).{1,24}") {
        let app = app(vec![get_route("/items/{id}".to_string())]);
        let (status, answer) = request(&app, "GET", &format!("/items/{}", percent_encode(&text)));
        prop_assert_eq!(status, StatusCode::OK);
        prop_assert_eq!(answer, json!({"route": 0, "params": {"id": text}}));
    }

    #[test]
    #[allow(clippy::literal_string_with_formatting_args, reason = "route templates have braces")]
    fn an_int_type_hint_admits_exactly_the_integers(
        text in prop_oneof![any::<i64>().prop_map(|n| n.to_string()), r"(?s).{1,24}"],
    ) {
        let mut route = get_route("/items/{id:int}".to_string());
        let schema = auto_generate_parameter_schema(&route.path).expect("the path has a type hint");
        route.parameter_validator = Some(ParameterValidator::new(schema).expect("schema compiles"));

        let (status, _) = request(&app(vec![route]), "GET", &format!("/items/{}", percent_encode(&text)));
        let expected = if text.parse::<i64>().is_ok() {
            StatusCode::OK
        } else {
            StatusCode::UNPROCESSABLE_ENTITY
        };
        prop_assert_eq!(status, expected);
    }
}
