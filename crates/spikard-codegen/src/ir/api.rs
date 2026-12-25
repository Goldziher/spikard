//! The root of the representation and its document-level metadata.

use indexmap::IndexMap;
use serde::Serialize;

use super::{Docs, Operation, SecurityScheme, Stream, TypeDef};

/// One spec document, independent of the format it was written in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Api {
    pub source: SpecSource,
    pub info: ApiInfo,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub servers: Vec<Server>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<Tag>,
    /// Every named type, keyed by [`TypeDef::name`].
    #[serde(skip_serializing_if = "IndexMap::is_empty")]
    pub types: IndexMap<String, TypeDef>,
    #[serde(skip_serializing_if = "IndexMap::is_empty")]
    pub security_schemes: IndexMap<String, SecurityScheme>,
    /// Request/response operations: HTTP routes and RPC methods.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub operations: Vec<Operation>,
    /// Long-lived message channels: `WebSocket` and server-sent event endpoints.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub streams: Vec<Stream>,
}

/// The format and version of the document an [`Api`] came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpecSource {
    pub format: SpecFormat,
    /// The version the document declares, such as `3.1.0`.
    pub version: String,
}

/// A supported spec format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SpecFormat {
    #[serde(rename = "openapi")]
    OpenApi,
    #[serde(rename = "asyncapi")]
    AsyncApi,
    #[serde(rename = "openrpc")]
    OpenRpc,
}

/// Title, version and legal metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApiInfo {
    pub title: String,
    pub version: String,
    #[serde(skip_serializing_if = "Docs::is_empty")]
    pub docs: Docs,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terms_of_service: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact: Option<Contact>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<License>,
}

/// Contact details of the API's owner.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Contact {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
}

/// The license of the API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct License {
    pub name: String,
    /// An SPDX expression.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identifier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// A place the API is served from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Server {
    /// The server's key or name: `AsyncAPI` and `OpenRPC` name servers, `OpenAPI` does not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The URL template. `AsyncAPI` hosts are joined with their protocol and path.
    pub url: String,
    /// The transport protocol when the format states it separately from the URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub variables: Vec<ServerVariable>,
}

/// A `{placeholder}` in a [`Server::url`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServerVariable {
    pub name: String,
    pub default: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// A label that groups operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Tag {
    pub name: String,
    #[serde(skip_serializing_if = "Docs::is_empty")]
    pub docs: Docs,
}
