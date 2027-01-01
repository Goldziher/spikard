//! Step 7: the `on_request` hooks, and the boundary that runs the `on_error` hooks and, for a response that step 13 did
//! not make, the `on_response` hooks.

use super::shield::catch_panic_for_hooks;
use super::{LayerState, RequestIdCell, Step, on_response};
use crate::error::{Error, FailureInfo};
use crate::lifecycle::{
    ErrorHook, HookOutcome, LifecycleHookPhase, LifecycleHooks, run_error_hooks, run_request_hooks,
};
use crate::query_parser::{parse_query_pairs_to_json, parse_query_string};
use crate::response::into_axum;
use crate::server::pipeline::{hook_span, run_on_response};
use crate::server::request_extraction::extract_cookies;
use crate::{ByteStream, HttpResponse, RequestData, ResponseBody, StreamError, TraceContext};
use axum::body::{Body, HttpBody, to_bytes};
use axum::extract::rejection::RawPathParamsRejection;
use axum::extract::{ConnectInfo, FromRequestParts, MatchedPath, RawPathParams, Request, State};
use axum::http::header::{CONTENT_ENCODING, CONTENT_LENGTH, COOKIE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use futures::{StreamExt, TryStreamExt};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use tracing::Instrument;

/// Run the `on_request` hooks before the later steps, and the `on_error` hooks when one of them fails.
///
/// Records [`Step::OnRequest`]. It then:
///
/// 1. builds `RequestData` from the head of the request, without the body, and runs [`run_request_hooks`];
/// 2. writes the headers, the extensions and a body that a hook set back to the request, and puts the data in its
///    extensions. The later steps keep the method and the URI of the client;
/// 3. calls `next`;
/// 4. runs the `on_response` hooks with [`on_response::run`], unless step 13 did;
/// 5. renders a failure of the server again with [`explain_failure`];
/// 6. runs [`run_error_hooks`] for a response that carries [`FailureInfo`], or whose status is 5xx, and for a panic. A
///    404 or 405 without a route, and a 4xx that the handler returned, are not failures.
///
/// A hook that answers skips to the `on_response` hooks. `on_error` runs for its response only when the status is 5xx.
///
/// A path parameter that is not valid UTF-8 gets 400 before any hook runs. The `on_error` hooks receive the request as
/// the `on_request` hooks left it, without the body and the claims.
pub async fn run(State(state): State<LayerState>, request: Request, next: Next) -> Response {
    state.probe.record(Step::OnRequest);
    let policy = state.policy_of(request.extensions());
    let hooks = Arc::clone(&policy.hooks);
    let (mut parts, body) = request.into_parts();
    let (path_params, invalid_path) = match path_params(&mut parts).await {
        Ok(params) => (params, None),
        Err(error) => (HashMap::new(), Some(error)),
    };
    let data = request_data(&parts, path_params);

    let has_hooks = !hooks.on_request_hooks().is_empty()
        || !hooks.on_response_hooks().is_empty()
        || !hooks.on_error_hooks().is_empty();
    if !has_hooks {
        if let Some(error) = invalid_path {
            return error.into_axum();
        }
        let id = parts.extensions.get::<RequestIdCell>().cloned();
        parts.extensions.insert(data);
        let response = next.run(Request::from_parts(parts, body)).await;
        return explain_failure(response, id.as_ref(), policy.expose_error_details);
    }

    let mut seen = data.clone();
    let cells = parts.extensions.clone();
    let steps = async {
        let outcome = match invalid_path {
            Some(error) => Err(error),
            None => run_on_request(&hooks, data, &seen).await,
        };
        match outcome {
            Ok(HookOutcome::Continue(data)) => {
                let (data, body) = write_back(&mut parts, data, body);
                seen = data.clone();
                parts.extensions.insert(data);
                let response = next.run(Request::from_parts(parts, body)).await;
                on_response::run(hooks.on_response_hooks(), response, &seen).await
            }
            Ok(HookOutcome::Respond(response)) => into_axum(response),
            Err(error) => error.into_axum(),
        }
    };
    let response = catch_panic_for_hooks(&cells, steps).await;
    let response = explain_failure(response, cells.get(), policy.expose_error_details);
    run_on_error(hooks.on_error_hooks(), response, &seen).await
}

async fn run_on_request(
    hooks: &LifecycleHooks,
    request: RequestData,
    received: &RequestData,
) -> Result<HookOutcome, Error> {
    if hooks.on_request_hooks().is_empty() {
        return Ok(HookOutcome::Continue(request));
    }
    let run = run_request_hooks(hooks.on_request_hooks(), request);
    match run.instrument(hook_span(LifecycleHookPhase::OnRequest)).await? {
        HookOutcome::Continue(request) => Ok(HookOutcome::Continue(request)),
        HookOutcome::Respond(response) => run_on_response(hooks.on_response_hooks(), response, received)
            .await
            .map(HookOutcome::Respond),
    }
}

/// The parameters of the matched route. A request without a route has none.
async fn path_params(parts: &mut Parts) -> Result<HashMap<String, String>, Error> {
    match RawPathParams::from_request_parts(parts, &()).await {
        Ok(params) => Ok(params
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect()),
        Err(RawPathParamsRejection::InvalidUtf8InPathParam(error)) => Err(Error::BadRequest {
            detail: error.body_text(),
        }),
        Err(_) => Ok(HashMap::new()),
    }
}

/// The request as far as its head describes it. The body counts as not read.
fn request_data(parts: &Parts, path_params: HashMap<String, String>) -> RequestData {
    let mut builder = RequestData::builder(parts.method.clone(), parts.uri.clone())
        .headers(parts.headers.clone())
        .cookies(extract_cookies(&parts.headers))
        .path_params(path_params)
        .extensions(parts.extensions.clone());

    if let Some(query) = parts.uri.query().filter(|query| !query.is_empty()) {
        let pairs = parse_query_string(query.as_bytes(), '&');
        let parsed = parse_query_pairs_to_json(&pairs, true);
        let mut raw: HashMap<String, Vec<String>> = HashMap::with_capacity(pairs.len());
        for (name, value) in pairs {
            raw.entry(name).or_default().push(value);
        }
        builder = builder.query(parsed, raw);
    }
    if let Some(path) = parts.extensions.get::<MatchedPath>() {
        builder = builder.route(path.as_str());
    }
    if let Some(ConnectInfo(address)) = parts.extensions.get::<ConnectInfo<SocketAddr>>() {
        builder = builder.remote_addr(*address);
    }
    if let Some(id) = parts.extensions.get::<RequestIdCell>().and_then(|cell| cell.0.get()) {
        builder = builder.request_id(Arc::clone(id));
    }
    if let Some(trace) = parts.extensions.get::<TraceContext>() {
        builder = builder.trace_context(trace.clone());
    }
    builder.build()
}

/// Give the later steps what the `on_request` hooks changed.
///
/// A hook can add or replace an extension but not remove one, because the later steps read their settings from there. A
/// body that a hook set takes the place of `body`, the one of the client.
fn write_back(parts: &mut Parts, mut data: RequestData, body: Body) -> (RequestData, Body) {
    let body = if data.is_body_read() {
        // ~keep The coding is the one of the body that the client sent.
        data.headers_mut().remove(CONTENT_ENCODING);
        Body::from(data.body().clone())
    } else {
        body
    };
    if !data
        .headers()
        .get_all(COOKIE)
        .iter()
        .eq(parts.headers.get_all(COOKIE).iter())
    {
        let cookies = extract_cookies(data.headers());
        data.set_cookies(cookies);
    }
    parts.headers.clone_from(data.headers());
    parts.extensions.extend(data.extensions().clone());
    data.extensions_mut().clone_from(&parts.extensions);
    (data, body)
}

/// Render the document of a failure of the server again, now that the request is known: with the request ID, and with
/// the cause if `ServerConfig::expose_error_details` is on.
///
/// A problem that the handler or a hook chose stays as it is.
fn explain_failure(response: Response, id: Option<&RequestIdCell>, expose_details: bool) -> Response {
    let id = id.and_then(|cell| cell.0.get());
    let Some(FailureInfo(error)) = response.extensions().get::<FailureInfo>().cloned() else {
        return response;
    };
    let is_described_by_the_server = error.status().is_server_error() && !matches!(&*error, Error::Problem(_));
    if !is_described_by_the_server || (id.is_none() && !expose_details) {
        return response;
    }

    let mut problem = error.to_client_problem(expose_details);
    if let Some(id) = id {
        problem = problem.with_request_id(id);
    }
    let (mut parts, _) = response.into_parts();
    parts.headers.remove(CONTENT_LENGTH);
    let body = into_axum(Error::from(problem).to_response()).into_body();
    Response::from_parts(parts, body)
}

/// Run the `on_error` hooks, if the response reports a failure.
async fn run_on_error(hooks: &[Arc<dyn ErrorHook>], response: Response, request: &RequestData) -> Response {
    if hooks.is_empty() {
        return response;
    }
    let Some(error) = failure_of(&response) else {
        return response;
    };

    let (parts, body) = response.into_parts();
    let response = read_response(parts.status, parts.headers, body)
        .await
        .unwrap_or_else(|cause| {
            tracing::error!(error = %cause, "the body of a failed response could not be read");
            error.to_response()
        });
    let run = run_error_hooks(hooks, &error, response, request);
    let mut response = into_axum(run.instrument(hook_span(LifecycleHookPhase::OnError)).await);
    // ~keep The outer layers read `FailureInfo` from here.
    response.extensions_mut().extend(parts.extensions);
    response
}

/// The failure that a response reports to the `on_error` hooks.
fn failure_of(response: &Response) -> Option<Arc<Error>> {
    let status = response.status();
    let Some(FailureInfo(error)) = response.extensions().get::<FailureInfo>() else {
        return status.is_server_error().then(|| Arc::new(Error::HandlerStatus(status)));
    };
    is_failure(error).then(|| Arc::clone(error))
}

/// Whether an error is a failure for the hooks. A 404 or 405 without a route, and a 4xx that the handler returned, are
/// answers.
pub fn is_failure(error: &Error) -> bool {
    match error {
        Error::RouteNotFound | Error::MethodNotAllowed { .. } => false,
        Error::HandlerStatus(status) => !status.is_client_error(),
        _ => true,
    }
}

/// Convert a response for the hooks. A body of known length is read, so that a failing hook does not lose it.
async fn read_response(status: StatusCode, mut headers: HeaderMap, body: Body) -> Result<HttpResponse, axum::Error> {
    let body = if body.size_hint().exact().is_some() {
        let bytes = to_bytes(body, usize::MAX).await?;
        if bytes.is_empty() {
            ResponseBody::Empty
        } else {
            // ~keep A hook can replace the body, and the server computes the length again.
            headers.remove(CONTENT_LENGTH);
            ResponseBody::Bytes(bytes)
        }
    } else {
        let stream = body.into_data_stream().map_err(StreamError::from_source);
        ResponseBody::Stream(ByteStream::from_boxed(stream.boxed()))
    };

    let mut response = HttpResponse::new(status).with_body(body);
    *response.headers_mut() = headers;
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::super::{auth, select_policy};
    use super::*;
    use crate::lifecycle::{HookError, error_hook, request_hook, response_hook};
    use crate::server::policy::{PolicyResolver, PolicyTable};
    use crate::server::route_table::{Endpoint, NewRoute, RouteFamily, RouteTable};
    use crate::service::AppResources;
    use crate::{BodyError, Claims, JwtConfig, ProblemCode, ProblemDetails, Route, ServerConfig};
    use axum::Router as AxumRouter;
    use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
    use axum::http::{HeaderName, HeaderValue, Uri};
    use axum::middleware::from_fn_with_state;
    use axum::response::IntoResponse;
    use axum::routing::{MethodRouter, get};
    use jsonwebtoken::{EncodingKey, Header, encode, get_current_timestamp};
    use serde_json::{Value, json};
    use spikard_core::di::DependencyError;
    use std::sync::{Mutex, PoisonError};
    use tower::ServiceExt;

    const TEMPLATE: &str = "/orders/{id}";
    const SECRET: &str = "a-test-secret-that-has-32-bytes!";

    /// `endpoint` at [`TEMPLATE`], and a 404 elsewhere, inside the policy selection and steps 7 and 8.
    fn app(config: &ServerConfig, endpoint: MethodRouter) -> AxumRouter {
        let mut resolver = PolicyResolver::new(config).expect("a valid configuration");
        let route = Route {
            path: TEMPLATE.to_string(),
            ..Route::default()
        };
        let policy = resolver
            .resolve(RouteFamily::User, TEMPLATE, &route)
            .expect("a valid route");
        let mut table = RouteTable::default();
        table
            .insert(NewRoute {
                family: RouteFamily::User,
                method: None,
                template: TEMPLATE.to_string(),
                endpoint: Endpoint::Service(MethodRouter::new()),
                policy,
            })
            .expect("a new route");
        let state = LayerState {
            policies: Arc::new(PolicyTable::new(&table, resolver.default_policy())),
            trusted_proxies: Arc::default(),
            resources: Arc::new(AppResources::start(&config.background_tasks).expect("no background tasks")),
            telemetry: Arc::default(),
            probe: super::super::StepProbe::default(),
        };

        let router = AxumRouter::new()
            .route(TEMPLATE, endpoint)
            .fallback(|| async { Error::RouteNotFound.into_axum() });
        let router = AxumRouter::layer(router, from_fn_with_state(state.clone(), auth::enforce));
        let router = AxumRouter::layer(router, from_fn_with_state(state.clone(), run));
        AxumRouter::layer(router, from_fn_with_state(state, select_policy))
    }

    fn with_hooks(hooks: LifecycleHooks) -> ServerConfig {
        ServerConfig {
            lifecycle_hooks: Some(Arc::new(hooks)),
            ..ServerConfig::default()
        }
    }

    fn request(uri: &'static str) -> Request {
        let mut request = Request::new(Body::from(r#"{"sku":"a-1"}"#));
        *request.uri_mut() = Uri::from_static(uri);
        request
    }

    async fn send(router: AxumRouter, request: Request) -> Response {
        router.oneshot(request).await.unwrap_or_else(|never| match never {})
    }

    async fn body_of(response: Response) -> String {
        let bytes = to_bytes(response.into_body(), usize::MAX).await.expect("a body");
        String::from_utf8(bytes.to_vec()).expect("a text body")
    }

    type Calls = Arc<Mutex<Vec<(ProblemCode, u16)>>>;

    /// An `on_error` hook that records its calls and marks the response.
    fn reporter() -> (Arc<dyn ErrorHook>, Calls) {
        let calls = Calls::default();
        let recorded = Arc::clone(&calls);
        let hook = error_hook("report", move |code: ProblemCode, mut response: HttpResponse| {
            recorded
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((code, response.status().as_u16()));
            async move {
                response
                    .headers_mut()
                    .insert("x-reported", HeaderValue::from_static("yes"));
                Ok(response)
            }
        });
        (hook, calls)
    }

    fn take(calls: &Calls) -> Vec<(ProblemCode, u16)> {
        std::mem::take(&mut *calls.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// The parts of the request data that a hook or a handler can see at the endpoint.
    async fn describe(request: Request) -> Response {
        let data = request.extensions().get::<RequestData>().expect("the request data");
        let header = |name: &str| {
            let of = |headers: &HeaderMap| headers.get(name).map(|value| value.to_str().expect("text").to_string());
            json!([of(data.headers()), of(request.headers())])
        };
        axum::Json(json!({
            "route": data.route(),
            "path_params": data.path_params(),
            "query": data.query(),
            "raw_query": data.raw_query(),
            "cookies": data.cookies(),
            "body_read": data.is_body_read(),
            "claims": data.claims().map(|claims| &claims.sub),
            "claims_extension": request.extensions().get::<Claims>().map(|claims| &claims.sub),
            "x-tenant": header("x-tenant"),
        }))
        .into_response()
    }

    async fn described(response: Response) -> Value {
        assert_eq!(response.status(), StatusCode::OK);
        serde_json::from_str(&body_of(response).await).expect("a JSON body")
    }

    #[tokio::test]
    async fn the_request_data_describes_the_head_of_the_request() {
        let mut request = request("/orders/a%20b?tag=x&tag=y");
        request
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_static("session=s-1"));

        let seen = described(send(app(&ServerConfig::default(), get(describe)), request).await).await;

        assert_eq!(seen["route"], TEMPLATE);
        assert_eq!(seen["path_params"], json!({"id": "a b"}));
        assert_eq!(seen["query"], json!({"tag": ["x", "y"]}));
        assert_eq!(seen["raw_query"], json!({"tag": ["x", "y"]}));
        assert_eq!(seen["cookies"], json!({"session": "s-1"}));
        assert_eq!(seen["body_read"], false);
    }

    #[tokio::test]
    async fn a_header_of_an_on_request_hook_reaches_the_handler() {
        let hook = request_hook("tenant", |mut request| async move {
            let headers = request.headers_mut();
            headers.insert("x-tenant", HeaderValue::from_static("acme"));
            headers.insert(COOKIE, HeaderValue::from_static("session=changed"));
            Ok(HookOutcome::Continue(request))
        });
        let config = with_hooks(LifecycleHooks::builder().on_request(hook).build());

        let seen = described(send(app(&config, get(describe)), request("/orders/7")).await).await;

        assert_eq!(seen["x-tenant"], json!(["acme", "acme"]));
        assert_eq!(seen["cookies"], json!({"session": "changed"}));
    }

    #[tokio::test]
    async fn an_on_request_hook_sees_no_body_and_the_later_steps_still_get_it() {
        let hook = request_hook("body", |mut request| async move {
            let not_read = request.json().err() == Some(BodyError::NotRead);
            let name = HeaderName::from_static("x-not-read");
            request
                .headers_mut()
                .insert(name, HeaderValue::from(u16::from(not_read)));
            Ok(HookOutcome::Continue(request))
        });
        let config = with_hooks(LifecycleHooks::builder().on_request(hook).build());
        let echo = get(|headers: HeaderMap, body: String| async move {
            let not_read = headers.get("x-not-read").cloned();
            assert_eq!(not_read, Some(HeaderValue::from_static("1")));
            body
        });

        let response = send(app(&config, echo), request("/orders/7")).await;

        assert_eq!(body_of(response).await, r#"{"sku":"a-1"}"#);
    }

    #[tokio::test]
    async fn a_body_of_an_on_request_hook_replaces_the_one_of_the_client() {
        let hook = request_hook("clean", |mut request| async move {
            request.set_json(json!({"sku": "clean"}));
            Ok(HookOutcome::Continue(request))
        });
        let config = with_hooks(LifecycleHooks::builder().on_request(hook).build());
        let echo = get(|headers: HeaderMap, body: String| async move {
            assert_eq!(headers[CONTENT_LENGTH], body.len().to_string());
            assert_eq!(headers[CONTENT_TYPE], "application/json");
            assert!(!headers.contains_key(CONTENT_ENCODING));
            body
        });
        let mut request = request("/orders/7");
        request
            .headers_mut()
            .insert(CONTENT_ENCODING, HeaderValue::from_static("gzip"));

        let response = send(app(&config, echo), request).await;

        assert_eq!(body_of(response).await, r#"{"sku":"clean"}"#);
    }

    #[tokio::test]
    async fn a_hook_cannot_drop_the_settings_of_the_later_steps() {
        let hook = request_hook("rebuild", |request| async move {
            let fresh = RequestData::builder(request.method().clone(), request.uri().clone()).build();
            Ok(HookOutcome::Continue(fresh))
        });
        let config = with_hooks(LifecycleHooks::builder().on_request(hook).build());
        let has_policy = get(|request: Request| async move {
            let data = request.extensions().get::<RequestData>().expect("the request data");
            let kept = |extensions: &axum::http::Extensions| extensions.get::<super::super::SelectedPolicy>().is_some();
            format!("{} {}", kept(request.extensions()), kept(data.extensions()))
        });

        let response = send(app(&config, has_policy), request("/orders/7")).await;

        assert_eq!(body_of(response).await, "true true");
    }

    #[tokio::test]
    async fn the_claims_of_the_token_are_added_to_the_request_data() {
        let config = ServerConfig {
            jwt_auth: Some(JwtConfig::from_secret(SECRET)),
            ..ServerConfig::default()
        };
        let claims = json!({"sub": "user-1", "exp": get_current_timestamp() + 60});
        let key = EncodingKey::from_secret(SECRET.as_bytes()).expect("a usable secret");
        let token = encode(&Header::default(), &claims, &key).expect("the token encodes");
        let mut request = request("/orders/7");
        request.headers_mut().insert(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {token}")).expect("a header value"),
        );

        let seen = described(send(app(&config, get(describe)), request).await).await;

        assert_eq!(seen["claims"], "user-1");
        assert_eq!(seen["claims_extension"], "user-1");
    }

    #[tokio::test]
    async fn a_hook_failure_with_quotes_is_a_problem() {
        let failed = request_hook("audit", |_request| async { Err(HookError::new(r#"disk "a" is full"#)) });
        let rejected = request_hook("tenant", |_request| async {
            Err(ProblemDetails::bad_request(r#"the tenant "a" is closed"#).into())
        });
        let cases = [
            (failed, 500, "The server failed to process the request"),
            (rejected, 400, r#"the tenant "a" is closed"#),
        ];

        for (hook, status, detail) in cases {
            let config = with_hooks(LifecycleHooks::builder().on_request(hook).build());

            let response = send(app(&config, get(describe)), request("/orders/7")).await;

            assert_eq!(response.status().as_u16(), status);
            assert_eq!(
                response.headers()[CONTENT_TYPE],
                "application/problem+json; charset=utf-8"
            );
            let problem: Value = serde_json::from_str(&body_of(response).await).expect("a JSON body");
            assert_eq!(problem["detail"], detail);
        }
    }

    #[tokio::test]
    #[allow(clippy::type_complexity, reason = "a table of test cases")]
    async fn on_error_fires_for() {
        let cases: [(&str, fn() -> Response, Option<(ProblemCode, u16)>); 10] = [
            ("a success", || StatusCode::OK.into_response(), None),
            ("a 4xx of the handler", || StatusCode::CONFLICT.into_response(), None),
            (
                "a 4xx that names the handler",
                || Error::HandlerStatus(StatusCode::CONFLICT).into_axum(),
                None,
            ),
            ("a missing file", || Error::RouteNotFound.into_axum(), None),
            (
                "an unknown method",
                || Error::MethodNotAllowed { allow: Vec::new() }.into_axum(),
                None,
            ),
            (
                "a 5xx of the handler",
                || StatusCode::BAD_GATEWAY.into_response(),
                Some((ProblemCode::InternalServerError, 502)),
            ),
            (
                "an error of the handler",
                || Error::internal("no database").into_axum(),
                Some((ProblemCode::InternalServerError, 500)),
            ),
            (
                "a request that fails validation",
                || Error::Validation { errors: Vec::new() }.into_axum(),
                Some((ProblemCode::ValidationError, 422)),
            ),
            (
                "a missing dependency",
                || Error::from(DependencyError::NotFound { key: "db".to_string() }).into_axum(),
                Some((ProblemCode::DependencyError, 500)),
            ),
            (
                "a response that fails validation",
                || Error::ResponseValidation { errors: Vec::new() }.into_axum(),
                Some((ProblemCode::ResponseValidationFailed, 500)),
            ),
        ];

        for (name, answer, expected) in cases {
            let (hook, calls) = reporter();
            let config = with_hooks(LifecycleHooks::builder().on_error(hook).build());

            let response = send(app(&config, get(move || async move { answer() })), request("/orders/7")).await;

            assert_eq!(take(&calls), Vec::from_iter(expected), "{name}");
            assert_eq!(
                response.headers().contains_key("x-reported"),
                expected.is_some(),
                "{name}"
            );
        }
    }

    #[tokio::test]
    async fn on_error_fires_for_a_hook_and_for_credentials_but_not_for_an_unknown_route() {
        let (hook, calls) = reporter();
        let broken = request_hook("audit", |_request| async { Err(HookError::new("disk full")) });
        let config = with_hooks(
            LifecycleHooks::builder()
                .on_request(broken)
                .on_error(hook.clone())
                .build(),
        );
        send(app(&config, get(describe)), request("/orders/7")).await;
        assert_eq!(take(&calls), [(ProblemCode::InternalServerError, 500)]);

        let config = ServerConfig {
            jwt_auth: Some(JwtConfig::from_secret(SECRET)),
            ..with_hooks(LifecycleHooks::builder().on_error(hook.clone()).build())
        };
        send(app(&config, get(describe)), request("/orders/7")).await;
        assert_eq!(take(&calls), [(ProblemCode::Unauthorized, 401)]);

        let config = with_hooks(LifecycleHooks::builder().on_error(hook).build());
        let response = send(app(&config, get(describe)), request("/unknown")).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert!(take(&calls).is_empty());
    }

    #[tokio::test]
    async fn on_error_fires_for_a_panic_with_the_request_that_the_hooks_left() {
        const MARKER: &str = "secret panic text";
        async fn panics() -> StatusCode {
            panic!("{MARKER}")
        }

        let broken = request_hook("audit", |request| async move {
            assert_ne!(request.path(), "/orders/hook", "{MARKER}");
            Ok(HookOutcome::Continue(request))
        });
        let (hook, calls) = reporter();
        let config = with_hooks(LifecycleHooks::builder().on_request(broken).on_error(hook).build());
        let router = app(&config, get(panics));

        for path in ["/orders/hook", "/orders/7"] {
            let cell = RequestIdCell::default();
            cell.0.set(Arc::from("req-1")).expect("an empty cell");
            let mut request = request(path);
            request.extensions_mut().insert(cell);

            let response = send(router.clone(), request).await;

            assert_eq!(take(&calls), [(ProblemCode::InternalServerError, 500)], "{path}");
            assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
            assert_eq!(response.headers()["x-reported"], "yes");
            let body = body_of(response).await;
            assert!(!body.contains(MARKER), "{body}");
            let problem: Value = serde_json::from_str(&body).expect("a JSON body");
            assert_eq!(problem["request_id"], "req-1");
        }
    }

    #[tokio::test]
    async fn the_request_data_has_the_peer_address_and_the_request_id() {
        let cell = RequestIdCell::default();
        cell.0.set(Arc::from("req-1")).expect("an empty cell");
        let peer = SocketAddr::from(([127, 0, 0, 1], 4000));
        let mut request = request("/orders/7");
        request.extensions_mut().insert(cell);
        request.extensions_mut().insert(ConnectInfo(peer));
        let echo = get(|request: Request| async move {
            let data = request.extensions().get::<RequestData>().expect("the request data");
            format!("{:?} {:?}", data.request_id(), data.remote_addr())
        });

        let response = send(app(&ServerConfig::default(), echo), request).await;

        assert_eq!(body_of(response).await, r#"Some("req-1") Some(127.0.0.1:4000)"#);
    }

    #[tokio::test]
    async fn a_path_parameter_that_is_not_utf_8_is_a_failure_before_the_hooks() {
        let (hook, calls) = reporter();
        let never = request_hook("never", |_request| async {
            Err(HookError::new("this hook must not run"))
        });
        let config = with_hooks(LifecycleHooks::builder().on_request(never).on_error(hook).build());

        let response = send(app(&config, get(describe)), request("/orders/%FF")).await;

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(take(&calls), [(ProblemCode::BadRequest, 400)]);
    }

    #[tokio::test]
    async fn an_answer_of_a_hook_skips_to_the_response_hooks() {
        for (status, reported) in [(StatusCode::OK, false), (StatusCode::SERVICE_UNAVAILABLE, true)] {
            let (hook, calls) = reporter();
            let answer = request_hook("answer", move |_request| async move {
                Ok(HookOutcome::Respond(HttpResponse::text("closed").with_status(status)))
            });
            let sign = response_hook("sign", |mut response| async move {
                response
                    .headers_mut()
                    .insert("x-signed", HeaderValue::from_static("yes"));
                Ok(response)
            });
            let hooks = LifecycleHooks::builder()
                .on_request(answer)
                .on_response(sign)
                .on_error(hook)
                .build();
            let endpoint = get(|| async { "the handler must not run" });

            let response = send(app(&with_hooks(hooks), endpoint), request("/orders/7")).await;

            assert_eq!(response.status(), status);
            assert_eq!(response.headers()["x-signed"], "yes");
            assert_eq!(take(&calls).len(), usize::from(reported), "{status}");
            assert_eq!(body_of(response).await, "closed");
        }
    }

    #[tokio::test]
    async fn a_failing_on_error_hook_keeps_the_original_response() {
        let broken = error_hook("report", |_code, _response| async { Err(HookError::new("no network")) });
        let config = with_hooks(LifecycleHooks::builder().on_error(broken).build());
        let endpoint = get(|| async { (StatusCode::BAD_GATEWAY, [("x-upstream", "down")], "upstream is down") });

        let response = send(app(&config, endpoint), request("/orders/7")).await;

        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
        assert_eq!(response.headers()["x-upstream"], "down");
        assert_eq!(body_of(response).await, "upstream is down");
    }

    #[tokio::test]
    async fn the_failure_and_the_length_of_the_response_are_right_after_an_on_error_hook() {
        let replace = error_hook("replace", |_code, response: HttpResponse| async move {
            Ok(response.with_body(ResponseBody::Text("sorry".to_string())))
        });
        let config = with_hooks(LifecycleHooks::builder().on_error(replace).build());
        let endpoint = get(|| async {
            let mut response = Error::internal("no database").into_axum();
            let length = response.body().size_hint().exact().expect("a known length");
            response.headers_mut().insert(CONTENT_LENGTH, HeaderValue::from(length));
            response
        });

        let response = send(app(&config, endpoint), request("/orders/7")).await;

        assert!(response.extensions().get::<FailureInfo>().is_some());
        assert_eq!(response.headers()[CONTENT_LENGTH], "5");
        assert_eq!(body_of(response).await, "sorry");
    }
}
