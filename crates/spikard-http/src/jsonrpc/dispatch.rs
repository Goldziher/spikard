//! The JSON-RPC endpoint of an application, built from its route table.

use super::http_handler::{JsonRpcState, handle_jsonrpc};
use super::method_registry::{JsonRpcMethodRegistry, MethodMetadata};
use super::openrpc::generate_openrpc_spec;
use super::router::JsonRpcRouter;
use crate::error::BuildError;
use crate::server::policy::RoutePolicy;
use crate::server::route_table::{Endpoint, RouteTable};
use crate::{JsonRpcConfig, JsonRpcMethodInfo, ServerConfig};
use axum::routing::{MethodRouter, post};
use serde_json::{Value, json};
use std::sync::Arc;

/// Finds the route of each JSON-RPC method.
pub(crate) struct JsonRpcDispatcher {
    methods: Arc<JsonRpcMethodRegistry>,
    enable_batch: bool,
    max_batch_size: usize,
    /// The policy of a call that names no method of the table
    #[allow(dead_code, reason = "a call to an unknown method does not pass it yet (#191)")]
    default_policy: Arc<RoutePolicy>,
}

impl JsonRpcDispatcher {
    /// Take the methods from the handler routes of `table`, which has to be complete.
    ///
    /// # Errors
    ///
    /// Returns [`BuildError::InvalidJsonRpcMethod`] for a method that a call cannot reach.
    pub(crate) fn from_table(
        table: &RouteTable,
        config: &JsonRpcConfig,
        default_policy: Arc<RoutePolicy>,
    ) -> Result<Self, BuildError> {
        let methods = JsonRpcMethodRegistry::new();
        for entry in table.iter() {
            let Endpoint::Handler(runtime) = &entry.endpoint else {
                continue;
            };
            let route = &runtime.route;
            let Some(info) = &route.jsonrpc_method else {
                continue;
            };
            methods
                .register(
                    &info.method_name,
                    Arc::new(runtime.without_parameters()),
                    describe(info),
                )
                .map_err(|error| BuildError::InvalidJsonRpcMethod {
                    method: info.method_name.clone(),
                    route: format!("{} {}", route.method.as_str(), route.path),
                    reason: error.to_string(),
                })?;
            tracing::debug!(
                rpc.method = %info.method_name,
                method = route.method.as_str(),
                route = %route.path,
                handler = %route.handler_name,
                "Registered JSON-RPC method"
            );
        }
        Ok(Self {
            methods: Arc::new(methods),
            enable_batch: config.enable_batch,
            max_batch_size: config.max_batch_size,
            default_policy,
        })
    }

    /// The `OpenRPC` document of the methods.
    ///
    /// # Errors
    ///
    /// Returns [`BuildError::Documentation`] when the document cannot be generated.
    pub(crate) fn openrpc_document(&self, config: &ServerConfig) -> Result<Value, BuildError> {
        generate_openrpc_spec(&self.methods, config).map_err(|reason| BuildError::Documentation { reason })
    }

    /// The endpoint that takes the calls.
    pub(crate) fn into_service(self) -> MethodRouter {
        let router = JsonRpcRouter::new(self.methods, self.enable_batch, self.max_batch_size);
        post(handle_jsonrpc).with_state(Arc::new(JsonRpcState {
            router: Arc::new(router),
        }))
    }
}

fn describe(info: &JsonRpcMethodInfo) -> MethodMetadata {
    let mut metadata = MethodMetadata::new(&info.method_name)
        .with_params_schema(info.params_schema.clone().unwrap_or_else(|| json!({})))
        .with_result_schema(info.result_schema.clone().unwrap_or_else(|| json!({})));
    if let Some(description) = &info.description {
        metadata = metadata.with_description(description);
    }
    if info.deprecated {
        metadata = metadata.mark_deprecated();
    }
    for tag in &info.tags {
        metadata = metadata.with_tag(tag);
    }
    metadata
}
