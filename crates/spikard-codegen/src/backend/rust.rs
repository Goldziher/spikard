//! The Rust back end.

use super::{FieldNames, Inputs, Limits, Profile};
use crate::escape::Language;
use crate::frontend::Support;
use crate::ir::{HttpMethod, MediaKind};

pub(super) const PROFILE: Profile = Profile {
    language: Language::Rust,
    template: include_str!("templates/rust.jinja"),
    style: "serde",
    support: Support {
        methods: &HttpMethod::ALL,
        request_bodies: &[MediaKind::Json],
        response_bodies: &[MediaKind::Json],
    },
    bodiless: &[],
    reserved_types: &[
        "App",
        "AppError",
        "Body",
        "Deserialize",
        "HandlerResult",
        "JsonSchema",
        "Method",
        "RequestContext",
        "Response",
        "RouteBuilder",
        "Serialize",
        "StatusCode",
    ],
    reserved_functions: &["build_app", "not_implemented", "parameter_schema"],
    reserved_fields: &[],
    fields: FieldNames::Convention,
    limits: Limits::Declaration,
    unknown_keywords: &[],
    extra_properties: true,
    lazy_references: true,
    any_union: true,
    literal: |_| true,
    // The pattern becomes part of a JSON Schema.
    pattern: |pattern| Some(pattern.to_owned()),
    inputs: Inputs::Request { validated: true },
};
