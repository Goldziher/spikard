//! The JSON-RPC endpoint of an application, built from its route table.
//!
//! A method is a route. Each call, and each item of a batch, passes steps 6, 8 and 11 to 13 of the request pipeline with
//! the settings of its route. The HTTP request that carries the calls passes the other steps once (ADR 0037).

use super::error::{CallFailure, problem_of, with_answer};
use super::http_handler::handle_jsonrpc;
use super::openrpc::generate_openrpc_spec;
use super::protocol::{InvalidRequest, JsonRpcRequest, JsonRpcResponse, JsonRpcResponseType, validate_method_name};
use crate::error::{BuildError, Error};
use crate::lifecycle::run_error_hooks;
use crate::server::layers::FailureReport;
use crate::server::layers::hooks::is_failure;
use crate::server::layers::shield::shield_task;
use crate::server::pipeline::{RouteRuntime, admit, execute, hook_span};
use crate::server::policy::RoutePolicy;
use crate::server::route_table::{Endpoint, RouteTable};
use crate::telemetry::names;
use crate::{
    JsonRpcConfig, JsonRpcMethodInfo, LifecycleHookPhase, ProblemCode, RequestData, Route, SchemaValidator,
    ServerConfig,
};
use axum::http::{Method, Uri};
use axum::routing::{MethodRouter, post};
use futures::{FutureExt, StreamExt, stream};
use serde_json::Value;
use spikard_core::{HttpResponse, ResponseBody};
use std::collections::BTreeMap;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use tracing::field::Empty;
use tracing::{Instrument, Span, info_span};

/// The calls of one batch that run at the same time.
const MAX_CONCURRENT_CALLS: usize = 8;

/// Finds the route of each JSON-RPC method and calls it.
pub(crate) struct JsonRpcDispatcher {
    /// The routes of the table that have a method, by its name. The request schema of each is the one for `params`.
    methods: BTreeMap<String, Arc<RouteRuntime>>,
    enable_batch: bool,
    max_batch_size: usize,
    /// The policy of a call that names no method of the table
    default_policy: Arc<RoutePolicy>,
}

/// What the endpoint answers.
#[derive(Debug)]
pub(super) enum JsonRpcReply {
    Single(JsonRpcResponseType),
    Batch(Vec<JsonRpcResponseType>),
    /// There were only notifications
    NoContent,
}

impl JsonRpcDispatcher {
    /// Take the methods from the handler routes of `table`, which has to be complete.
    ///
    /// # Errors
    ///
    /// Returns [`BuildError::InvalidJsonRpcMethod`] for a method that a call cannot reach or that two routes have, and
    /// [`BuildError::InvalidSchema`] for a schema of the `params` that cannot be compiled.
    pub(crate) fn from_table(
        table: &RouteTable,
        config: &JsonRpcConfig,
        default_policy: Arc<RoutePolicy>,
    ) -> Result<Self, BuildError> {
        let mut methods: BTreeMap<String, Arc<RouteRuntime>> = BTreeMap::new();
        for entry in table.iter() {
            let Endpoint::Handler(runtime) = &entry.endpoint else {
                continue;
            };
            let Some(info) = &runtime.route.jsonrpc_method else {
                continue;
            };
            let name = &info.method_name;
            let route = label(&runtime.route);
            let invalid = |reason: String| BuildError::InvalidJsonRpcMethod {
                method: name.clone(),
                route: route.clone(),
                reason,
            };
            check_method(name, &runtime.template).map_err(invalid)?;
            if let Some(existing) = methods.get(name) {
                return Err(invalid(format!(
                    "the route {} has this method already",
                    label(&existing.route)
                )));
            }
            let runtime = with_params_schema(runtime, info).map_err(|reason| BuildError::InvalidSchema {
                route: route.clone(),
                reason: format!("the schema of the JSON-RPC params: {reason}"),
            })?;
            tracing::debug!(rpc.method = %name, %route, "Registered JSON-RPC method");
            methods.insert(name.clone(), runtime);
        }
        Ok(Self {
            methods,
            enable_batch: config.enable_batch,
            max_batch_size: config.max_batch_size,
            default_policy,
        })
    }

    /// The `OpenRPC` document of the methods, with the schemas that a call is checked against.
    ///
    /// # Errors
    ///
    /// Returns [`BuildError::Documentation`] when the document cannot be generated.
    pub(crate) fn openrpc_document(&self, config: &ServerConfig) -> Result<Value, BuildError> {
        let routes = self.methods.values().map(|runtime| &runtime.route);
        generate_openrpc_spec(routes, config).map_err(|reason| BuildError::Documentation { reason })
    }

    /// The endpoint that takes the calls.
    pub(crate) fn into_service(self) -> MethodRouter {
        post(handle_jsonrpc).with_state(Arc::new(self))
    }

    /// Answer the body of an HTTP request. `carrier` is that request as step 8 left it.
    pub(super) async fn handle(&self, body: &str, carrier: &RequestData) -> JsonRpcReply {
        let document = match serde_json::from_str::<Value>(body) {
            Ok(document) => document,
            Err(error) => return refuse(CallFailure::parse_error(&error)),
        };
        let items = match document {
            Value::Array(items) => items,
            item => {
                let answer = self.answer(item, carrier).await;
                return answer.map_or(JsonRpcReply::NoContent, JsonRpcReply::Single);
            }
        };
        if let Err(reason) = self.check_batch(items.len()) {
            return refuse(CallFailure::invalid_request(reason));
        }

        let calls: Vec<_> = items.into_iter().map(|item| self.answer(item, carrier)).collect();
        let answers: Vec<Option<JsonRpcResponseType>> =
            stream::iter(calls).buffered(MAX_CONCURRENT_CALLS).collect().await;
        let answers: Vec<_> = answers.into_iter().flatten().collect();
        if answers.is_empty() {
            JsonRpcReply::NoContent
        } else {
            JsonRpcReply::Batch(answers)
        }
    }

    fn check_batch(&self, size: usize) -> Result<(), String> {
        if !self.enable_batch {
            return Err("Batch requests are not enabled".to_string());
        }
        if size == 0 {
            return Err("A batch cannot be empty".to_string());
        }
        if size > self.max_batch_size {
            return Err(format!(
                "The batch has {size} calls; the limit is {}",
                self.max_batch_size
            ));
        }
        Ok(())
    }

    /// Answer one value of the body. `None` for a notification, also when it fails.
    async fn answer(&self, item: Value, carrier: &RequestData) -> Option<JsonRpcResponseType> {
        let request = match JsonRpcRequest::parse(item) {
            Ok(request) => request,
            // ~keep A value that is not a request is not a notification either, so it always gets an answer.
            Err(InvalidRequest { reason, id }) => {
                let response = CallFailure::invalid_request(reason).into_response(id);
                return Some(JsonRpcResponseType::Error(response));
            }
        };
        let is_notification = request.is_notification();
        let JsonRpcRequest { method, params, id, .. } = request;

        let span = self.call_span(&method);
        let outcome = self
            .invoke(&method, params.unwrap_or_default(), carrier)
            .instrument(span.clone())
            .await;
        if let Err(failure) = &outcome {
            span.record(names::JSONRPC_ERROR_CODE.name, failure.code);
        }
        if is_notification {
            if let Err(failure) = outcome {
                tracing::debug!(rpc.method = %method, code = failure.code, "a JSON-RPC notification failed");
            }
            return None;
        }
        let id = id.unwrap_or_default();
        Some(match outcome {
            Ok(result) => JsonRpcResponseType::Success(JsonRpcResponse::success(result, id)),
            Err(failure) => JsonRpcResponseType::Error(failure.into_response(id)),
        })
    }

    /// The span of a call. The client can send any name, so one that is not in the table is
    /// [`names::OTHER_METHOD`].
    fn call_span(&self, name: &str) -> Span {
        let method = if self.methods.contains_key(name) {
            name
        } else {
            names::OTHER_METHOD
        };
        info_span!(
            names::JSONRPC_CALL_SPAN.name,
            { names::RPC_SYSTEM.name } = "jsonrpc",
            { names::RPC_METHOD.name } = method,
            { names::JSONRPC_ERROR_CODE.name } = Empty,
        )
    }

    /// Call the route of a method, and run its `on_error` hooks if the call fails.
    ///
    /// The hooks get the call with its `params` as the body. The response they return is not used, because the client
    /// gets an error object. They do not run for an unknown method, a call over the rate limit or a 4xx that the
    /// handler answered.
    ///
    /// The caller of an unknown method needs the credentials of the server, like that of an unknown route.
    async fn invoke(&self, name: &str, params: Value, carrier: &RequestData) -> Result<Value, CallFailure> {
        let runtime = self.methods.get(name);
        let policy = runtime.map_or(&self.default_policy, |runtime| &runtime.policy);
        let mut request = runtime.map_or_else(|| carrier.clone(), |runtime| request_for(runtime, carrier));
        request.set_json(params);
        let hooks = policy.hooks.on_error_hooks();
        let seen = (!hooks.is_empty()).then(|| request.clone());

        let (error, body) = match call_route(name, runtime, policy, request).await {
            Ok(response) => {
                let status = response.status();
                let body = value_of(response);
                if !status.is_client_error() && !status.is_server_error() {
                    return Ok(body);
                }
                (Error::HandlerStatus(status), body)
            }
            Err(error) => {
                error.log_failure();
                if error.status().is_server_error() {
                    report_failure(carrier);
                }
                (error, Value::Null)
            }
        };

        let status = error.status();
        let response = error.to_response();
        let mut problem = problem_of(&error, &response, carrier.request_id(), policy.expose_error_details);
        if status.is_client_error() {
            problem = with_answer(problem, status, body);
        }
        if let Some(seen) = seen
            && is_failure(&error)
            && !is_outside_hooks(&error)
        {
            // ~keep A panic of a hook must not end the other calls of the batch.
            let run = run_error_hooks(hooks, &error, response, &seen);
            shield_task(run.instrument(hook_span(LifecycleHookPhase::OnError))).await;
        }
        Err(CallFailure::new(status, problem))
    }
}

/// An answer to the whole body, which has no `id`.
fn refuse(failure: CallFailure) -> JsonRpcReply {
    JsonRpcReply::Single(JsonRpcResponseType::Error(failure.into_response(Value::Null)))
}

/// The steps of a call. A panic becomes an error, so that it ends one call and not the others of the batch.
async fn call_route(
    name: &str,
    runtime: Option<&Arc<RouteRuntime>>,
    policy: &RoutePolicy,
    mut request: RequestData,
) -> Result<HttpResponse, Error> {
    let steps = async {
        admit(policy, &mut request).await?;
        let Some(runtime) = runtime else {
            return Err(Error::Rejected {
                code: ProblemCode::JsonrpcMethodNotFound,
                detail: Some(format!("No method has the name '{name}'")),
                retry_after: None,
            });
        };
        execute(runtime, request).await
    };
    let response = AssertUnwindSafe(steps)
        .catch_unwind()
        .await
        .unwrap_or_else(|payload| Err(Error::from_panic(payload.as_ref())))?;
    if matches!(response.body(), ResponseBody::Stream(_) | ResponseBody::Events(_)) {
        return Err(Error::internal("a JSON-RPC method cannot answer with a stream"));
    }
    Ok(response)
}

/// A request to the route of a method, with the credentials, the query and the context of the request that carried the
/// call.
fn request_for(runtime: &RouteRuntime, carrier: &RequestData) -> RequestData {
    let mut builder = RequestData::builder(Method::from(&runtime.route.method), uri_of(&runtime.template, carrier))
        .headers(carrier.headers().clone())
        .cookies(carrier.cookies().clone())
        .query(carrier.query().clone(), carrier.raw_query().clone())
        .route(Arc::clone(&runtime.template))
        .trace_context(carrier.trace_context().clone())
        .extensions(carrier.extensions().clone());
    if let Some(id) = carrier.request_id() {
        builder = builder.request_id(id);
    }
    if let Some(address) = carrier.remote_addr() {
        builder = builder.remote_addr(address);
    }
    builder.build()
}

/// The path of a route without parameters, with the query of the carrying request.
fn uri_of(template: &str, carrier: &RequestData) -> Uri {
    let mut target = template.replace("{{", "{").replace("}}", "}");
    if let Some(query) = carrier.uri().query() {
        target.push('?');
        target.push_str(query);
    }
    // ~keep A path with characters that a URI cannot hold is reachable through JSON-RPC only.
    Uri::try_from(target).unwrap_or_else(|_| carrier.uri().clone())
}

/// The body of an answer: text that is not JSON is a string, and no body is `null`.
fn value_of(response: HttpResponse) -> Value {
    let (_, _, body) = response.into_parts();
    let bytes = match body {
        ResponseBody::Json(value) => return value,
        ResponseBody::Bytes(bytes) => bytes,
        ResponseBody::Text(text) => text.into(),
        _ => return Value::Null,
    };
    if bytes.is_empty() {
        return Value::Null;
    }
    serde_json::from_slice(&bytes).unwrap_or_else(|_| {
        let text = std::str::from_utf8(&bytes).unwrap_or("[binary data]");
        Value::String(text.to_string())
    })
}

/// Tell step 2 of the carrying HTTP request that a call failed, which the 200 of the response does not show.
fn report_failure(carrier: &RequestData) {
    if let Some(report) = carrier.extensions().get::<FailureReport>() {
        report.mark_failed();
    }
}

/// Whether an HTTP request with this failure would not reach the `on_error` hooks: step 6 is outside them, and an
/// unknown method is like an unknown route.
const fn is_outside_hooks(error: &Error) -> bool {
    matches!(
        error,
        Error::RateLimited { .. }
            | Error::Rejected {
                code: ProblemCode::JsonrpcMethodNotFound,
                ..
            }
    )
}

fn label(route: &Route) -> String {
    format!("{} {}", route.method.as_str(), route.path)
}

/// Why a call could not name the method or reach its route.
fn check_method(name: &str, template: &str) -> Result<(), String> {
    validate_method_name(name)?;
    if name.starts_with("rpc.") {
        return Err("names that start with `rpc.` are reserved by JSON-RPC".to_string());
    }
    if template.replace("{{", "").replace("}}", "").contains('{') {
        return Err("the path has parameters, for which a call has no values".to_string());
    }
    Ok(())
}

/// The route with the schema for `params` as its request schema, if the method has one.
fn with_params_schema(runtime: &Arc<RouteRuntime>, info: &JsonRpcMethodInfo) -> Result<Arc<RouteRuntime>, String> {
    let Some(schema) = &info.params_schema else {
        return Ok(Arc::clone(runtime));
    };
    let validator = SchemaValidator::new(schema.clone())?;
    Ok(Arc::new(RouteRuntime {
        route: Route {
            request_validator: Some(Arc::new(validator)),
            ..runtime.route.clone()
        },
        template: Arc::clone(&runtime.template),
        handler: Arc::clone(&runtime.handler),
        capabilities: runtime.capabilities.clone(),
        policy: Arc::clone(&runtime.policy),
        dependencies: Arc::clone(&runtime.dependencies),
        container: runtime.container.clone(),
        multipart: runtime.multipart,
        probe: runtime.probe.clone(),
    }))
}

#[cfg(test)]
mod tests;
