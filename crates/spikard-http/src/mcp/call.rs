//! One `tools/call`: the arguments become a request, which runs through the pipeline of the route from step 6 on.

use crate::auth::Claims;
use crate::error::Error;
use crate::server::layers::{FailureReport, SelectedPolicy, Step, StepProbe, auth, rate_limit};
use crate::server::pipeline::RouteRuntime;
use crate::{ProblemFieldError, RequestData};
use axum::body::{Body, HttpBody};
use axum::extract::{MatchedPath, Request};
use axum::http::header::{ACCEPT, CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_TYPE, RETRY_AFTER, TRANSFER_ENCODING};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, Uri};
use axum::response::Response;
use futures::FutureExt;
use serde_json::{Value, json};
use spikard_core::{RouteTool, ToolRequest};
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use tower::ServiceExt;

/// The headers of the request to the endpoint that describe that request only.
const CARRIER_HEADERS: [&str; 4] = ["mcp-protocol-version", "mcp-method", "mcp-name", "mcp-session-id"];

/// A tool and the route that it calls.
pub(super) struct ToolRoute {
    pub(super) tool: RouteTool,
    pub(super) runtime: Arc<RouteRuntime>,
    /// The query parameters that carry an API key, which a call takes over from the request to the endpoint
    pub(super) credential_query: Vec<String>,
}

/// Call the route of a tool and return the result of the tool.
///
/// `pipeline` holds steps 7, 8 and 10 to 13 of the route, and `carrier` is the request to the endpoint. The call has
/// the credentials, the headers and the client address of that request.
pub(super) async fn call(
    route: &ToolRoute,
    pipeline: &axum::Router,
    probe: &StepProbe,
    carrier: &Parts,
    arguments: Option<Value>,
) -> Value {
    let response = AssertUnwindSafe(run(route, pipeline, probe, carrier, arguments))
        .catch_unwind()
        .await
        .unwrap_or_else(|payload| {
            let error = Error::from_panic(payload.as_ref());
            error.into_axum()
        });
    // ~keep The answer of the endpoint is a 200, which does not show a failure of the server.
    if response.status().is_server_error()
        && let Some(report) = carrier.extensions.get::<FailureReport>()
    {
        report.mark_failed();
    }
    result_of(&route.tool, response).await
}

/// The response that the route gives to the call.
async fn run(
    route: &ToolRoute,
    pipeline: &axum::Router,
    probe: &StepProbe,
    carrier: &Parts,
    arguments: Option<Value>,
) -> Response {
    let policy = &route.runtime.policy;
    probe.record(Step::RateLimit);
    if let Err(error) = rate_limit::check_call(policy, &carrier.extensions) {
        return error.into_axum();
    }

    let built = route
        .tool
        .map_arguments(arguments)
        .and_then(|mapped| request_for(route, carrier, mapped));
    let mut request = match built {
        Ok(request) => request,
        Err(errors) => {
            // ~keep Only a caller that the route admits learns what is wrong with the arguments.
            return match auth::authenticate(policy, &carrier.headers, &carrier.uri).await {
                Ok(_) => Error::Validation { errors }.into_axum(),
                Err(error) => error.into_axum(),
            };
        }
    };
    request.extensions_mut().insert(SelectedPolicy(Arc::clone(policy)));

    let answer = async {
        match pipeline.clone().oneshot(request).await {
            Ok(response) => response,
            Err(never) => match never {},
        }
    };
    match policy.timeout {
        Some(after) => tokio::time::timeout(after, answer)
            .await
            .unwrap_or_else(|_| Error::Timeout { after }.into_axum()),
        None => answer.await,
    }
}

/// The HTTP request that stands for the arguments of a call.
fn request_for(route: &ToolRoute, carrier: &Parts, mapped: ToolRequest) -> Result<Request, Vec<ProblemFieldError>> {
    let mut target = path_of(&route.runtime.template, &mapped)?;
    let mut query: Vec<String> = mapped
        .query
        .iter()
        .map(|(name, value)| format!("{}={}", urlencoding::encode(name), urlencoding::encode(value)))
        .collect();
    let credential_pairs = carrier.uri.query().unwrap_or_default().split('&').filter(|pair| {
        let name = pair.split('=').next().unwrap_or_default();
        let name = urlencoding::decode(name).unwrap_or_default();
        route.credential_query.iter().any(|credential| *credential == name)
    });
    query.extend(credential_pairs.map(str::to_owned));
    if !query.is_empty() {
        target.push('?');
        target.push_str(&query.join("&"));
    }
    let uri = Uri::try_from(target).map_err(|_| vec![invalid("arguments", "arguments", "The URL is too long")])?;

    let mut headers = carrier.headers.clone();
    for name in [
        CONTENT_TYPE,
        CONTENT_LENGTH,
        CONTENT_ENCODING,
        TRANSFER_ENCODING,
        ACCEPT,
    ] {
        headers.remove(name);
    }
    for name in CARRIER_HEADERS {
        headers.remove(name);
    }
    for (name, value) in &mapped.headers {
        let (Ok(header), Ok(value)) = (HeaderName::try_from(name), HeaderValue::from_str(value)) else {
            return Err(vec![invalid("headers", name, "This is not a header")]);
        };
        headers.insert(header, value);
    }
    let body = mapped.body.map_or_else(Body::empty, |body| {
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        Body::from(body.to_string())
    });

    // ~keep What the steps of the request to the endpoint left behind must not count for the call.
    let mut extensions = carrier.extensions.clone();
    extensions.remove::<RequestData>();
    extensions.remove::<Claims>();
    extensions.remove::<MatchedPath>();
    extensions.remove::<SelectedPolicy>();

    let mut request = Request::new(body);
    *request.method_mut() = Method::from(&route.runtime.route.method);
    *request.uri_mut() = uri;
    *request.headers_mut() = headers;
    *request.extensions_mut() = extensions;
    Ok(request)
}

/// The path of the route with the path parameters of the call, percent-encoded.
fn path_of(template: &str, mapped: &ToolRequest) -> Result<String, Vec<ProblemFieldError>> {
    let mut path = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(index) = rest.find(['{', '}']) {
        let (literal, tail) = rest.split_at(index);
        path.push_str(literal);
        // A doubled brace stands for one brace. ~keep
        if let Some(brace) = ["{{", "}}"].into_iter().find(|brace| tail.starts_with(brace)) {
            path.push_str(&urlencoding::encode(&brace[..1]));
            rest = &tail[2..];
            continue;
        }
        let Some((name, after)) = tail.strip_prefix('{').and_then(|tail| tail.split_once('}')) else {
            path.push_str(tail);
            return Ok(path);
        };
        let (is_catch_all, name) = name.strip_prefix('*').map_or((false, name), |name| (true, name));
        let Some(value) = mapped.path_params.get(name) else {
            return Err(vec![invalid("path", name, "Field required")]);
        };
        if is_catch_all {
            let segments: Vec<_> = value.split('/').map(urlencoding::encode).collect();
            path.push_str(&segments.join("/"));
        } else {
            path.push_str(&urlencoding::encode(value));
        }
        rest = after;
    }
    path.push_str(rest);
    Ok(path)
}

fn invalid(part: &str, name: &str, message: &str) -> ProblemFieldError {
    ProblemFieldError {
        error_type: "validation_error".to_string(),
        loc: vec![part.to_string(), name.to_string()],
        msg: message.to_string(),
        input: None,
        ctx: None,
    }
}

/// The result of a tool for the response of its route.
///
/// A 4xx or 5xx is an error of the tool, whose structured content is the problem document.
async fn result_of(tool: &RouteTool, response: Response) -> Value {
    let status = response.status();
    // ~keep A body of unknown size is a stream, which can be endless.
    if !response.body().is_end_stream() && response.body().size_hint().exact().is_none() {
        return failure("A tool cannot answer with a stream");
    }
    let retry_after = retry_after(response.headers());
    let bytes = match axum::body::to_bytes(response.into_body(), usize::MAX).await {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::error!(%error, "the response of a tool call could not be read");
            return failure("The response could not be read");
        }
    };
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return failure("A tool cannot answer with binary data");
    };
    let mut body: Option<Value> = serde_json::from_str(text).ok();
    let mut content = Vec::new();
    if !text.is_empty() {
        content.push(json!({ "type": "text", "text": text }));
    }

    let is_error = status.is_client_error() || status.is_server_error();
    if !is_error && tool.definition().output_schema.is_some() {
        body = body.map(|body| tool.wrap_output(body));
    }
    let mut result = json!({ "content": content, "isError": is_error });
    if let Some(mut body) = body.filter(Value::is_object) {
        if is_error && let Some(seconds) = retry_after {
            body["retry_after"] = Value::from(seconds);
        }
        result["structuredContent"] = body;
    }
    result
}

fn retry_after(headers: &HeaderMap) -> Option<u64> {
    headers.get(RETRY_AFTER)?.to_str().ok()?.parse().ok()
}

/// A result of a tool that failed for a reason that has no response.
fn failure(text: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": true })
}
