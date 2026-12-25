//! Request/response operations and their parameters, bodies and responses.

use std::fmt;

use serde::Serialize;

use super::{Docs, Schema, SecurityRequirement, Server};

/// One HTTP route or RPC method.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Operation {
    /// The declared identifier, or one derived from the method and path. Unique within the
    /// document. Untrusted spec text when declared.
    pub id: String,
    /// Whether the document declared [`Operation::id`].
    pub declared_id: bool,
    pub binding: OperationBinding,
    /// JSON Pointer to the operation in the source document.
    pub pointer: String,
    #[serde(skip_serializing_if = "Docs::is_empty")]
    pub docs: Docs,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// In document order, which is the positional order of an `OpenRPC` method.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<Parameter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_body: Option<Body>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub responses: Vec<Response>,
    /// The alternatives a caller may authenticate with, including the document-wide default. Empty
    /// means the operation is public.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub security: Vec<SecurityRequirement>,
    /// Servers that replace [`Api::servers`](super::Api::servers) for this operation.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub servers: Vec<Server>,
}

/// How a caller addresses an [`Operation`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "protocol", rename_all = "snake_case")]
pub enum OperationBinding {
    Http {
        method: HttpMethod,
        /// The path template, such as `/users/{id}`.
        path: String,
    },
    JsonRpc {
        /// The method name on the wire, such as `users.list`.
        method: String,
        params: ParamsStructure,
    },
}

/// How a JSON-RPC method accepts its params.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ParamsStructure {
    ByName,
    ByPosition,
    #[default]
    Either,
}

/// An HTTP method `OpenAPI` can describe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HttpMethod {
    Get,
    Put,
    Post,
    Delete,
    Options,
    Head,
    Patch,
    Trace,
}

impl HttpMethod {
    pub const ALL: [Self; 8] = [
        Self::Get,
        Self::Put,
        Self::Post,
        Self::Delete,
        Self::Options,
        Self::Head,
        Self::Patch,
        Self::Trace,
    ];

    /// Parse the lower-case key of an `OpenAPI` path item.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Some(match key {
            "get" => Self::Get,
            "put" => Self::Put,
            "post" => Self::Post,
            "delete" => Self::Delete,
            "options" => Self::Options,
            "head" => Self::Head,
            "patch" => Self::Patch,
            "trace" => Self::Trace,
            _ => return None,
        })
    }

    /// The method name on the wire.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Put => "PUT",
            Self::Post => "POST",
            Self::Delete => "DELETE",
            Self::Options => "OPTIONS",
            Self::Head => "HEAD",
            Self::Patch => "PATCH",
            Self::Trace => "TRACE",
        }
    }
}

impl fmt::Display for HttpMethod {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A named input of an operation or stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Parameter {
    /// The parameter name on the wire.
    pub name: String,
    pub location: ParameterLocation,
    pub required: bool,
    pub schema: Schema,
    pub encoding: ParameterEncoding,
    #[serde(skip_serializing_if = "Docs::is_empty")]
    pub docs: Docs,
}

/// Where a [`Parameter`] is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ParameterLocation {
    /// A placeholder in a path or channel address.
    Path,
    Query,
    Header,
    Cookie,
    /// A member of the JSON-RPC `params` value.
    RpcParams,
}

/// How a [`Parameter`] is written on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "as", rename_all = "snake_case")]
pub enum ParameterEncoding {
    /// An `OpenAPI` style, with the defaults of its location written out.
    Styled {
        style: ParameterStyle,
        explode: bool,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        allow_reserved: bool,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        allow_empty_value: bool,
    },
    /// A value serialised as `content_type`, such as JSON in a query parameter.
    Content { content_type: String },
    /// A JSON value inside the message, as in JSON-RPC.
    Json,
}

/// An `OpenAPI` parameter style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ParameterStyle {
    Matrix,
    Label,
    Form,
    Simple,
    SpaceDelimited,
    PipeDelimited,
    DeepObject,
}

/// A request body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Body {
    pub required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub content: Vec<MediaType>,
}

/// One representation of a body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MediaType {
    /// A media type or range, such as `application/json` or `image/*`.
    pub content_type: String,
    /// JSON Pointer to the media type in the source document, inside the reusable body or response if
    /// the operation refers to one.
    pub pointer: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schema: Option<Schema>,
    /// Per-field encoding of a multipart or form body.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<PartEncoding>,
    #[serde(skip_serializing_if = "Docs::is_empty")]
    pub docs: Docs,
}

impl MediaType {
    /// How a body of this type is read and written.
    #[must_use]
    pub fn kind(&self) -> MediaKind {
        MediaKind::of(&self.content_type)
    }
}

/// The families of media types a back end treats alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKind {
    /// `application/json` and every `+json` type.
    Json,
    /// `application/x-www-form-urlencoded`.
    Form,
    /// `multipart/form-data` and the other multipart types.
    Multipart,
    /// `text/*`, except XML.
    Text,
    /// Everything else, such as XML, images and media ranges like `*/*`.
    Other,
}

impl MediaKind {
    /// Classify a media type, ignoring its parameters and case.
    #[must_use]
    pub fn of(content_type: &str) -> Self {
        let essence = content_type
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        match essence.split_once('/') {
            Some(("application", "json")) => Self::Json,
            Some((_, subtype)) if subtype.ends_with("+json") => Self::Json,
            Some(("application", "x-www-form-urlencoded")) => Self::Form,
            Some(("multipart", _)) => Self::Multipart,
            Some(("text", subtype)) if subtype != "xml" && !subtype.ends_with("+xml") => Self::Text,
            _ => Self::Other,
        }
    }
}

/// How one field of a multipart or form body is written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PartEncoding {
    pub field: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<ParameterStyle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explode: Option<bool>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub allow_reserved: bool,
}

/// One outcome of an operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Response {
    pub condition: ResponseCondition,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<Header>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub content: Vec<MediaType>,
}

/// When a [`Response`] applies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "on", rename_all = "snake_case")]
pub enum ResponseCondition {
    /// An HTTP status code.
    Status { code: u16 },
    /// A class of status codes: `4` for `4XX`.
    StatusClass { class: u16 },
    /// Any status no other response covers.
    Default,
    /// The result of a JSON-RPC call; `name` is the name of its content descriptor. A method without
    /// it can only be called as a notification, which gets no answer.
    RpcResult { name: String },
    /// A JSON-RPC error. The response content is its `data`, with the value the document gives as an
    /// example.
    RpcError { code: i64, message: String },
}

/// A response or message header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Header {
    pub name: String,
    pub required: bool,
    /// The media type of the value when the spec gives one (`content`), such as `application/json`.
    /// Otherwise the value is written in the `simple` style.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    pub schema: Schema,
    #[serde(skip_serializing_if = "Docs::is_empty")]
    pub docs: Docs,
}

#[cfg(test)]
mod tests {
    use super::MediaKind;

    #[test]
    fn media_types_are_classified_without_parameters_and_case() {
        for (content_type, kind) in [
            ("application/json", MediaKind::Json),
            ("Application/JSON; charset=utf-8", MediaKind::Json),
            ("application/problem+json", MediaKind::Json),
            ("application/x-www-form-urlencoded", MediaKind::Form),
            ("multipart/form-data", MediaKind::Multipart),
            ("text/csv", MediaKind::Text),
            ("text/xml", MediaKind::Other),
            ("application/xml", MediaKind::Other),
            ("application/jsonlines", MediaKind::Other),
            ("*/*", MediaKind::Other),
        ] {
            assert_eq!(MediaKind::of(content_type), kind, "{content_type}");
        }
    }
}
