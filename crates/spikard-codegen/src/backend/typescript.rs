//! The TypeScript back end.

use super::{FieldNames, File, Inputs, Limits, Methods, Part, Profile, Streams, pattern};
use crate::escape::Language;
use crate::frontend::Support;
use crate::ir::{HttpMethod, MediaKind};

pub(super) const PROFILE: Profile = Profile {
    language: Language::TypeScript,
    template: concat!(
        include_str!("templates/typescript_macros.jinja"),
        include_str!("templates/typescript.jinja")
    ),
    extension: "ts",
    files: &[
        File::new("models", Part::Models),
        File::new("routes", Part::Routes),
        File::new("handlers", Part::Handlers),
        File::new("client", Part::Client).with_template(concat!(
            include_str!("templates/typescript_macros.jinja"),
            include_str!("templates/typescript_client.jinja")
        )),
        File::new("operations", Part::Tests)
            .with_template(concat!(
                include_str!("templates/typescript_macros.jinja"),
                include_str!("templates/typescript_tests.jinja")
            ))
            .with_extension("test.ts"),
    ],
    style: "zod",
    support: Support {
        methods: &[
            HttpMethod::Get,
            HttpMethod::Put,
            HttpMethod::Post,
            HttpMethod::Delete,
            HttpMethod::Options,
            HttpMethod::Head,
            HttpMethod::Patch,
        ],
        request_bodies: &[MediaKind::Json],
        response_bodies: &[MediaKind::Json],
    },
    bodiless: &[HttpMethod::Get, HttpMethod::Head, HttpMethod::Options],
    reserved_types: &[
        "App",
        "Credentials",
        "JwtAuthConfig",
        "NotImplementedError",
        "Security",
        "TypedRequest",
        "TypedResponse",
    ],
    reserved_functions: &["createApp", "process", "refusal", "required", "security", "z"],
    reserved_fields: &[],
    fields: FieldNames::Convention,
    limits: Limits::Value,
    unknown_keywords: &["uniqueItems"],
    extra_properties: true,
    lazy_references: true,
    any_union: true,
    literal: |value| !(value.is_array() || value.is_object()),
    pattern: pattern::portable,
    // The template writes a schema with these types for the route.
    inputs: Inputs::Request { validated: false },
    streams: Streams {
        template: include_str!("templates/typescript_streams.jinja"),
        files: &[
            File::new("models", Part::Models),
            File::new("routes", Part::Routes),
            File::new("handlers", Part::Handlers),
            File::new("channels", Part::Tests).with_extension("test.ts"),
        ],
        reserved_types: &[],
        reserved_functions: &[],
        is_available: false,
        has_request: true,
        has_push: true,
    },
    json_rpc: Methods {
        template: concat!(
            include_str!("templates/typescript_macros.jinja"),
            include_str!("templates/json_rpc/typescript.jinja")
        ),
        files: &[
            File::new("models", Part::Models),
            File::new("routes", Part::Routes),
            File::new("handlers", Part::Handlers),
        ],
        reserved_functions: &["constructor"],
    },
};
