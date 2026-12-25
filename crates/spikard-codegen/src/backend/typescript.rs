//! The TypeScript back end.

use super::{FieldNames, File, Inputs, Limits, Part, Profile, pattern};
use crate::escape::Language;
use crate::frontend::Support;
use crate::ir::{HttpMethod, MediaKind};

pub(super) const PROFILE: Profile = Profile {
    language: Language::TypeScript,
    template: include_str!("templates/typescript.jinja"),
    extension: "ts",
    files: &[
        File::new("models", Part::Models),
        File::new("routes", Part::Routes),
        File::new("handlers", Part::Handlers),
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
    bodiless: &[],
    reserved_types: &[
        "App",
        "Credentials",
        "JwtAuthConfig",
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
    // The schemas of the parameters are attached to the route, which does not enforce them yet.
    inputs: Inputs::Request { validated: false },
};
