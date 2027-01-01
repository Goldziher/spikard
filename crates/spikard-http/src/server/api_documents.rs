//! The endpoints of the API documents: OpenAPI with its pages, AsyncAPI and OpenRPC.

use super::docs_ui;
use crate::asyncapi::{
    AsyncApiConfig, AsyncApiState, handle_asyncapi_json, handle_asyncapi_parse, handle_asyncapi_validate,
};
use crate::error::BuildError;
use crate::openapi::generate_openapi_spec;
use crate::{OpenApiConfig, Route, RouteMetadata, SchemaRegistry, ServerConfig};
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderValue, Method};
use axum::routing::{MethodRouter, get, post};
use bytes::Bytes;
use serde_json::Value;
use std::sync::Arc;

const OPENRPC_PATH: &str = "/openrpc.json";

/// An endpoint for one method of one path.
pub(crate) struct DocumentEndpoint {
    pub(crate) method: Method,
    pub(crate) template: String,
    pub(crate) service: MethodRouter,
}

impl DocumentEndpoint {
    fn get(template: impl Into<String>, service: MethodRouter) -> Self {
        Self {
            method: Method::GET,
            template: template.into(),
            service,
        }
    }

    fn post(template: impl Into<String>, service: MethodRouter) -> Self {
        Self {
            method: Method::POST,
            template: template.into(),
            service,
        }
    }
}

/// The `OpenAPI` document of the routes, and the pages that show it.
///
/// # Errors
///
/// Returns [`BuildError::Documentation`] when the document cannot be generated.
pub(crate) fn openapi(
    openapi: &OpenApiConfig,
    routes: &[RouteMetadata],
    config: &ServerConfig,
) -> Result<Vec<DocumentEndpoint>, BuildError> {
    let document = generate_openapi_spec(routes, openapi, &SchemaRegistry::new(), Some(config)).map_err(|error| {
        BuildError::Documentation {
            reason: error.to_string(),
        }
    })?;
    let document = serde_json::to_vec(&document).map_err(|error| BuildError::Documentation {
        reason: format!("the OpenAPI document cannot be serialized: {error}"),
    })?;

    let mut endpoints = vec![DocumentEndpoint::get(&openapi.openapi_json_path, json(document.into()))];
    endpoints.extend(
        docs_ui::pages(openapi)
            .into_iter()
            .map(|(template, page)| DocumentEndpoint::get(template, page)),
    );
    Ok(endpoints)
}

/// The registered `AsyncAPI` document, and the development endpoints if they are enabled.
pub(crate) fn asyncapi(config: &AsyncApiConfig) -> Vec<DocumentEndpoint> {
    let state = AsyncApiState {
        registered_spec: config.spec.clone().map(Arc::new),
    };
    let mut endpoints = vec![DocumentEndpoint::get(
        "/asyncapi.json",
        get(handle_asyncapi_json).with_state(state),
    )];
    if config.enable_dev_endpoints {
        endpoints.extend([
            DocumentEndpoint::post("/asyncapi/parse", post(handle_asyncapi_parse)),
            DocumentEndpoint::post("/asyncapi/validate", post(handle_asyncapi_validate)),
        ]);
    }
    endpoints
}

/// The `OpenRPC` document.
pub(crate) fn openrpc(document: &Value) -> DocumentEndpoint {
    DocumentEndpoint::get(OPENRPC_PATH, json(document.to_string().into()))
}

/// The literal `OpenRPC` document that a route supplies in `Route::openrpc_spec`, if any.
///
/// The server has one document, but each route can carry one. If two routes disagree, serving either would make the
/// published contract depend on the order of the routes, so that is an error. ~keep
///
/// # Errors
///
/// Returns [`BuildError::Documentation`] when two routes supply different documents.
pub(crate) fn supplied_openrpc<'a>(routes: impl Iterator<Item = &'a Route>) -> Result<Option<Value>, BuildError> {
    let mut supplied: Option<(&str, &Value)> = None;
    for route in routes {
        let Some(document) = &route.openrpc_spec else {
            continue;
        };
        match supplied {
            Some((first, existing)) if existing != document => {
                return Err(BuildError::Documentation {
                    reason: format!(
                        "routes '{first}' and '{}' supply different OpenRPC spec documents, but only one document can \
                         be served at {OPENRPC_PATH}",
                        route.path
                    ),
                });
            }
            Some(_) => {}
            None => supplied = Some((route.path.as_str(), document)),
        }
    }
    Ok(supplied.map(|(_, document)| document.clone()))
}

fn json(document: Bytes) -> MethodRouter {
    let content_type = HeaderValue::from_static("application/json");
    get(move || async move { ([(CONTENT_TYPE, content_type)], document) })
}
