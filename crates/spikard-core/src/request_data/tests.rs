use super::*;
use serde_json::json;

fn post(content_type: &'static str, body: &'static [u8]) -> RequestData {
    RequestData::builder(Method::POST, Uri::from_static("/items"))
        .header(CONTENT_TYPE, HeaderValue::from_static(content_type))
        .body(Bytes::from_static(body))
        .build()
}

fn strings<const N: usize>(entries: [(&str, &str); N]) -> HashMap<String, String> {
    entries
        .into_iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect()
}

fn wire() -> Value {
    json!({
        "path_params": {"user_id": "123"},
        "query_params": {"page": "1"},
        "raw_query_params": {"page": ["1"]},
        "body": {"name": "test"},
        "raw_body": null,
        "headers": {"content-type": "application/json"},
        "cookies": {"session": "abc"},
        "method": "POST",
        "path": "/api/users"
    })
}

fn decode(value: Value) -> Result<RequestData, serde_json::Error> {
    serde_json::from_value(value)
}

#[test]
fn a_new_request_has_no_parts() {
    let request = RequestData::default();

    assert_eq!(request.method(), Method::GET);
    assert_eq!(request.path(), "/");
    assert_eq!(request.route(), None);
    assert!(request.headers().is_empty());
    assert!(request.cookies().is_empty());
    assert!(request.path_params().is_empty());
    assert_eq!(request.query(), &json!({}));
    assert!(request.raw_query().is_empty());
    assert_eq!(request.validated_params(), None);
    assert!(request.body().is_empty());
    assert!(!request.is_body_read());
    assert_eq!(request.json(), Err(BodyError::NotRead));
    assert_eq!(request.claims(), None);
    assert_eq!(request.request_id(), None);
    assert_eq!(request.remote_addr(), None);
    assert!(request.dependencies().is_none());
    assert!(request.extensions().is_empty());
}

#[test]
fn every_accessor_returns_what_the_builder_got() {
    let addr = SocketAddr::from(([127, 0, 0, 1], 4000));
    let mut dependencies = ResolvedDependencies::new();
    dependencies.insert("answer".to_string(), Arc::new(42i32));
    let mut extensions = Extensions::new();
    extensions.insert(7u8);
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let raw = HashMap::from([("tag".to_string(), vec!["a".to_string(), "b".to_string()])]);

    let request = RequestData::builder(Method::PUT, Uri::from_static("/users/9?tag=a&tag=b"))
        .route("/users/{id}")
        .headers(headers)
        .cookies(strings([("session", "xyz")]))
        .path_params(strings([("id", "9")]))
        .query(json!({"tag": ["a", "b"]}), raw.clone())
        .validated_params(json!({"id": 9}))
        .body(Bytes::from_static(b"{\"name\":\"John\"}"))
        .claims(Arc::new(Claims::new("user", 1)))
        .request_id("req-1")
        .remote_addr(addr)
        .dependencies(Arc::new(dependencies))
        .extensions(extensions)
        .build();

    assert_eq!(request.method(), Method::PUT);
    assert_eq!(request.uri().query(), Some("tag=a&tag=b"));
    assert_eq!(request.path(), "/users/9");
    assert_eq!(request.route(), Some("/users/{id}"));
    assert_eq!(request.content_type(), Some("application/json"));
    assert_eq!(request.cookie("session"), Some("xyz"));
    assert_eq!(request.cookie("absent"), None);
    assert_eq!(request.path_params(), &strings([("id", "9")]));
    assert_eq!(request.query(), &json!({"tag": ["a", "b"]}));
    assert_eq!(request.raw_query(), &raw);
    assert_eq!(request.validated_params(), Some(&json!({"id": 9})));
    assert_eq!(request.json(), Ok(&json!({"name": "John"})));
    assert_eq!(request.claims().map(|claims| claims.sub.as_str()), Some("user"));
    assert_eq!(request.request_id(), Some("req-1"));
    assert_eq!(request.remote_addr(), Some(addr));
    let answer = request.dependencies().and_then(|deps| deps.get::<i32>("answer"));
    assert_eq!(answer.as_deref(), Some(&42));
    assert_eq!(request.extensions().get::<u8>(), Some(&7));
}

#[test]
fn repeated_and_non_utf8_headers_are_kept() {
    let request = RequestData::builder(Method::GET, Uri::from_static("/"))
        .header(http::header::ACCEPT, HeaderValue::from_static("text/html"))
        .header(http::header::ACCEPT, HeaderValue::from_static("application/json"))
        .header(
            HeaderName::from_static("x-name"),
            HeaderValue::from_bytes(b"caf\xe9").unwrap(),
        )
        .build();

    let accept: Vec<_> = request.headers().get_all("accept").iter().collect();
    assert_eq!(accept, ["text/html", "application/json"]);
    assert_eq!(
        request.header("X-Name").map(HeaderValue::as_bytes),
        Some(&b"caf\xe9"[..])
    );

    let wire = serde_json::to_value(&request).unwrap();
    assert_eq!(wire["headers"]["accept"], "text/html, application/json");
    assert_eq!(wire["headers"]["x-name"], "caf\u{fffd}");
    assert_eq!(
        wire["headers_multi"],
        json!({"accept": ["text/html", "application/json"], "x-name": ["caf\u{fffd}"]})
    );
}

#[test]
fn repeated_cookie_headers_are_joined_with_a_semicolon() {
    let request = RequestData::builder(Method::GET, Uri::from_static("/"))
        .header(COOKIE, HeaderValue::from_static("a=1"))
        .header(COOKIE, HeaderValue::from_static("b=2"))
        .build();

    let wire = serde_json::to_value(&request).unwrap();
    assert_eq!(wire["headers"]["cookie"], "a=1; b=2");
}

#[test]
fn an_empty_body_is_null() {
    let request = post("application/json", b"");

    assert!(request.is_body_read());
    assert_eq!(request.json(), Ok(&Value::Null));
    assert_eq!(request.json_as::<Option<u8>>(), Ok(None));
}

#[test]
fn json_content_types_are_parsed() {
    for content_type in [
        "application/json",
        "Application/JSON; charset=utf-8",
        "application/vnd.api+json",
    ] {
        assert_eq!(
            post(content_type, b"[1,2]").json(),
            Ok(&json!([1, 2])),
            "{content_type}"
        );
    }

    let undeclared = RequestData::builder(Method::POST, Uri::from_static("/"))
        .body(Bytes::from_static(b"true"))
        .build();
    assert_eq!(undeclared.json(), Ok(&json!(true)));
}

#[test]
fn another_content_type_is_not_json() {
    for content_type in [
        "text/plain",
        "json",
        "application/x-www-form-urlencoded",
        "",
        "application/grpc+json",
        "application/grpc-web+json",
    ] {
        let expected = BodyError::NotJson {
            content_type: Some(content_type.to_string()),
        };
        assert_eq!(post(content_type, b"1").json(), Err(expected), "{content_type:?}");
    }
}

#[test]
fn malformed_json_reports_its_position() {
    let request = post("application/json", b"{\"a\":\n}");

    let error = BodyError::InvalidJson { line: 2, column: 1 };
    assert_eq!(request.json(), Err(error.clone()));
    assert_eq!(request.json_as::<Value>(), Err(error.clone()));
    assert_eq!(
        error.to_string(),
        "the request body is not valid JSON at line 2, column 1"
    );
}

#[test]
fn json_as_reports_a_type_that_does_not_match() {
    let request = post("application/json", br#"{"age":"old"}"#);

    assert!(matches!(
        request.json_as::<HashMap<String, u8>>(),
        Err(BodyError::Deserialize { .. })
    ));
    assert_eq!(
        request.json_as::<HashMap<String, String>>(),
        Ok(strings([("age", "old")]))
    );
}

#[test]
fn clones_share_the_parsed_json() {
    let request = post("application/json", b"{\"a\":1}");
    let clone = request.clone();

    let parsed: *const Value = request.json().unwrap();
    assert!(std::ptr::eq(parsed, clone.json().unwrap()));
    assert!(std::ptr::eq(request.headers(), clone.headers()));
    assert!(std::ptr::eq(request.query(), clone.query()));
}

#[test]
fn clones_share_the_trace_context() {
    let request = RequestData::default();
    let clone = request.clone();

    assert_eq!(clone.trace_context(), request.trace_context());

    let context = TraceContext::new_root();
    let request = RequestData::builder(Method::GET, Uri::from_static("/"))
        .trace_context(context.clone())
        .build();
    assert_eq!(request.trace_context(), &context);
}

#[test]
fn replacing_the_body_leaves_an_earlier_clone_unchanged() {
    let mut request = post("text/plain", b"old");
    request
        .headers_mut()
        .insert(TRANSFER_ENCODING, HeaderValue::from_static("chunked"));
    let before = request.clone();

    request.set_json(json!({"new": true}));

    assert_eq!(request.body(), &Bytes::from_static(b"{\"new\":true}"));
    assert_eq!(request.json(), Ok(&json!({"new": true})));
    assert_eq!(request.content_type(), Some("application/json"));
    assert_eq!(request.header(CONTENT_LENGTH).unwrap(), "12");
    assert_eq!(request.header(TRANSFER_ENCODING), None);
    assert_eq!(before.body(), &Bytes::from_static(b"old"));
    assert_eq!(before.content_type(), Some("text/plain"));

    request.set_body(Bytes::from_static(b"[3]"), HeaderValue::from_static("application/json"));
    assert_eq!(request.json(), Ok(&json!([3])));
    assert_eq!(request.header(CONTENT_LENGTH).unwrap(), "3");
}

#[test]
fn parsed_fields_do_not_replace_the_bytes_of_a_form() {
    let mut request = post("application/x-www-form-urlencoded", b"a=1");

    request.set_parsed_body(json!({"a": "1"}));

    assert_eq!(request.json(), Ok(&json!({"a": "1"})));
    assert_eq!(request.body(), &Bytes::from_static(b"a=1"));
}

#[test]
fn the_received_body_does_not_change_the_headers() {
    let mut request = RequestData::builder(Method::POST, Uri::from_static("/"))
        .header(CONTENT_TYPE, HeaderValue::from_static("application/json"))
        .build();
    assert_eq!(request.json(), Err(BodyError::NotRead));

    request.mark_body_read(Bytes::from_static(b"1"));

    assert_eq!(request.json(), Ok(&json!(1)));
    assert_eq!(request.headers().len(), 1);
}

#[test]
fn a_discarded_raw_body_leaves_the_parsed_value() {
    let mut request = post("application/json", b"{\"a\":1}");

    request.discard_raw_body();

    let wire = serde_json::to_value(&request).unwrap();
    assert_eq!(wire["body"], json!({"a": 1}));
    assert_eq!(wire["raw_body"], Value::Null);
}

#[test]
fn the_wire_body_is_null_when_the_body_is_not_json() {
    for request in [post("application/json", b"{"), post("text/plain", b"{")] {
        let wire = serde_json::to_value(&request).unwrap();
        assert_eq!(wire["body"], Value::Null);
        assert_eq!(wire["raw_body"], json!([123]));
    }
}

#[test]
fn the_wire_body_is_parsed_without_a_content_type() {
    for (body, expected) in [(r#"{"a":1}"#, json!({"a": 1})), ("not json", Value::Null)] {
        let request = RequestData::builder(Method::POST, Uri::from_static("/"))
            .body(Bytes::from_static(body.as_bytes()))
            .build();

        assert_eq!(serde_json::to_value(&request).unwrap()["body"], expected);
    }
}

#[test]
fn cleared_claims_stay_in_an_earlier_clone() {
    let mut request = RequestData::builder(Method::GET, Uri::from_static("/"))
        .claims(Arc::new(Claims::new("user", 1)))
        .build();
    let before = request.clone();

    request.clear_claims();

    assert_eq!(request.claims(), None);
    assert_eq!(before.claims().map(|claims| claims.sub.as_str()), Some("user"));
}

#[test]
fn the_wire_form_round_trips() {
    let raw = HashMap::from([("tags".to_string(), vec!["rust".to_string(), "http".to_string()])]);
    let request = RequestData::builder(Method::DELETE, Uri::from_static("/api/items/123"))
        .header(http::header::ACCEPT, HeaderValue::from_static("a"))
        .header(http::header::ACCEPT, HeaderValue::from_static("b"))
        .cookies(strings([("session", "こんにちは")]))
        .path_params(strings([("id", "用户")]))
        .query(json!({"tags": ["rust", "http"]}), raw)
        .validated_params(json!({"id": 1}))
        .body(Bytes::from_static(b"\"demo\""))
        .claims(Arc::new(Claims::new("user", 1)))
        .request_id("req-1")
        .build();

    let wire = serde_json::to_value(&request).unwrap();
    let decoded = decode(wire.clone()).unwrap();

    assert_eq!(decoded.headers(), request.headers());
    assert_eq!(decoded.body(), request.body());
    assert_eq!(decoded.claims(), request.claims());
    assert_eq!(decoded.trace_context(), request.trace_context());
    assert_eq!(serde_json::to_value(&decoded).unwrap(), wire);
}

#[test]
fn a_wire_request_without_the_optional_keys_is_accepted() {
    let request = decode(wire()).unwrap();

    assert_eq!(request.method(), Method::POST);
    assert_eq!(request.path(), "/api/users");
    assert_eq!(request.path_params(), &strings([("user_id", "123")]));
    assert_eq!(request.content_type(), Some("application/json"));
    assert_eq!(request.cookie("session"), Some("abc"));
    assert_eq!(request.json(), Ok(&json!({"name": "test"})));
    assert_eq!(request.body(), &Bytes::from_static(b"{\"name\":\"test\"}"));
    assert_eq!(request.claims(), None);
}

#[test]
fn a_wire_request_without_a_body_counts_as_read() {
    let mut value = wire();
    value["body"] = Value::Null;

    let request = decode(value).unwrap();

    assert!(request.is_body_read());
    assert_eq!(request.json(), Ok(&Value::Null));
}

#[test]
fn every_required_wire_key_is_checked() {
    for key in [
        "path_params",
        "query_params",
        "raw_query_params",
        "body",
        "headers",
        "cookies",
        "method",
        "path",
    ] {
        let mut value = wire();
        value.as_object_mut().unwrap().remove(key);
        let error = decode(value).unwrap_err().to_string();
        assert!(error.contains("missing field"), "{key}: {error}");
    }
}

#[test]
fn invalid_wire_values_are_rejected() {
    for (key, value) in [
        ("extra_field", json!("not allowed")),
        ("raw_body", json!("not-bytes")),
        ("method", json!("GET /")),
        ("path", json!("no leading slash")),
        ("headers", json!({"bad name": "value"})),
        ("headers", json!({"x-split": "a\r\nb"})),
        ("trace_context", json!({"traceparent": "00"})),
    ] {
        let mut request = wire();
        request[key] = value.clone();
        assert!(decode(request).is_err(), "{key}: {value}");
    }
}
