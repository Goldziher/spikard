//! The intermediate representation every spec front end fills and every language back end renders.
//!
//! A front end (see [`crate::frontend`]) turns one spec document into an [`Api`]. A back end reads
//! only the [`Api`]; it never sees the source document. The split is recorded in ADR 0032.
//!
//! # What an `Api` holds
//!
//! | Concept | Type | Filled from |
//! | --- | --- | --- |
//! | Types | [`TypeDef`], [`Schema`], [`Type`] | `components.schemas` and inline schemas of every format |
//! | Operations | [`Operation`] | `OpenAPI` path methods, `OpenRPC` methods |
//! | Parameters | [`Parameter`] | `OpenAPI` parameters, `OpenRPC` params, `AsyncAPI` channel parameters |
//! | Security | [`SecurityScheme`], [`SecurityRequirement`] | `OpenAPI` and `AsyncAPI` security |
//! | Streams | [`Stream`] | `AsyncAPI` channels, messages and operations |
//!
//! # Guarantees a back end can rely on
//!
//! - **Named shapes.** Every object, enum and union is a [`TypeDef`] in [`Api::types`], including the
//!   ones written inline. A [`Schema`] refers to them through [`Type::Named`], and every such name
//!   exists in the map.
//! - **Flattened inheritance.** A [`Shape::Struct`] built from `allOf` lists its inherited fields.
//! - **Effective security.** [`Operation::security`] already includes the document-wide default.
//! - **Normalised nullability.** `nullable: true`, `type: [T, "null"]` and `oneOf: [T, null]` all
//!   become [`Facets::nullable`].
//! - **Fixed order.** Collections keep the order of the source document, so iteration is
//!   deterministic.
//!
//! # Names are untrusted spec text
//!
//! Names, descriptions, enum values, defaults and examples are copied from the spec unescaped. The
//! names of inline shapes are synthesised in `PascalCase`, but component names are verbatim. A back
//! end must turn every string into an identifier, literal or comment through [`crate::escape`].

mod api;
mod operation;
mod security;
mod stream;
mod types;

pub(crate) use types::ConstraintConflict;

pub use api::{Api, ApiInfo, Contact, License, Server, ServerVariable, SpecFormat, SpecSource, Tag};
pub use operation::{
    Body, Header, HttpMethod, MediaKind, MediaType, Operation, OperationBinding, Parameter, ParameterEncoding,
    ParameterLocation, ParameterStyle, ParamsStructure, PartEncoding, Response, ResponseCondition,
};
pub use security::{ApiKeyLocation, OAuthFlow, SchemeUse, SecurityRequirement, SecurityScheme, SecuritySchemeKind};
pub use stream::{Stream, StreamAction, StreamMessage, StreamOperation, StreamReply, StreamTransport};
pub use types::{
    AdditionalProperties, Constraints, Discriminator, DiscriminatorMapping, Docs, EnumBase, ExternalDocs, Facets,
    Field, Schema, Shape, Type, TypeDef, TypeOrigin, UnionMatching,
};
