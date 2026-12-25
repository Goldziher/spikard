//! The Ruby back end.

use super::{FieldNames, File, Inputs, Limits, Methods, Part, Profile, Streams, pattern};
use crate::escape::{Escaped, IdentifierKind, Language, Scope};
use crate::frontend::Support;
use crate::ir::{HttpMethod, MediaKind, Parameter, ParameterLocation};

pub(super) const PROFILE: Profile = Profile {
    language: Language::Ruby,
    template: concat!(
        include_str!("templates/ruby_macros.jinja"),
        include_str!("templates/ruby.jinja")
    ),
    extension: "rb",
    files: &[
        File::new("models", Part::Models),
        File::new("routes", Part::Routes),
        File::new("handlers", Part::Handlers),
        File::new("client", Part::Client).with_template(concat!(
            include_str!("templates/ruby_macros.jinja"),
            include_str!("templates/ruby_client.jinja")
        )),
        File::new("operations_spec", Part::Tests).with_template(concat!(
            include_str!("templates/ruby_macros.jinja"),
            include_str!("templates/ruby_tests.jinja")
        )),
    ],
    style: "dry-struct",
    support: Support {
        methods: &HttpMethod::ALL,
        request_bodies: &[MediaKind::Json],
        response_bodies: &[MediaKind::Json],
    },
    bodiless: &[
        HttpMethod::Get,
        HttpMethod::Head,
        HttpMethod::Options,
        HttpMethod::Trace,
    ],
    // Besides the names of the generated code, the constants of the libraries it loads: a model with one of
    // these would reopen it.
    reserved_types: &[
        "Answers",
        "ApiClient",
        "App",
        "ArgumentError",
        "Dry",
        "Errno",
        "Handlers",
        "IPAddr",
        "JSON",
        "Net",
        "OpenSSL",
        "RSpec",
        "RbConfig",
        "Refusals",
        "Resolv",
        "Routes",
        "SecureRandom",
        "Security",
        "Socket",
        "Spikard",
        "Timeout",
        "Types",
        "URI",
        "Zlib",
    ],
    reserved_functions: &[],
    reserved_fields: &[],
    fields: FieldNames::Convention,
    limits: Limits::Value,
    unknown_keywords: &["multipleOf", "uniqueItems"],
    extra_properties: false,
    lazy_references: false,
    any_union: true,
    literal: |value| !(value.is_array() || value.is_object()),
    pattern: pattern::ruby,
    inputs: Inputs::Arguments(argument),
    streams: Streams {
        template: include_str!("templates/ruby_streams.jinja"),
        files: &[
            File::new("models", Part::Models),
            File::new("routes", Part::Routes),
            File::new("handlers", Part::Handlers),
            File::new("channels_spec", Part::Tests),
        ],
        reserved_types: &[],
        reserved_functions: &[],
        is_available: false,
        has_request: true,
        has_push: true,
    },
    json_rpc: Methods {
        template: include_str!("templates/json_rpc/ruby.jinja"),
        files: &[
            File::new("models", Part::Models),
            File::new("routes", Part::Routes),
            File::new("handlers", Part::Handlers),
        ],
        reserved_functions: &["raise"],
    },
};

/// The runtime passes path and query parameters to the keyword argument of the same name, and
/// rejects a request that lacks one of them.
fn argument(parameter: &Parameter, names: &mut Scope) -> Result<Escaped, String> {
    match parameter.location {
        ParameterLocation::Path => Ok(names.claim(&parameter.name, IdentifierKind::Variable)),
        ParameterLocation::Query if parameter.required => names
            .claim_exact(&parameter.name, IdentifierKind::Variable)
            .ok_or_else(|| "its name is not a free Ruby identifier".to_owned()),
        ParameterLocation::Query => Err("an argument would make it required".to_owned()),
        _ => Err("only path and query parameters are passed".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::argument;
    use crate::escape::{Language, Scope};
    use crate::frontend::openapi;

    #[test]
    fn only_required_path_and_query_parameters_are_arguments() {
        let parameters: Vec<_> = [
            ("userId", "path", true),
            ("limit", "query", true),
            ("page-size", "query", true),
            ("offset", "query", false),
            ("X-Request-Id", "header", true),
        ]
        .iter()
        .map(|(name, location, required)| {
            serde_json::json!({ "name": name, "in": location, "required": required, "schema": { "type": "string" } })
        })
        .collect();
        let document = serde_json::json!({
            "openapi": "3.1.0",
            "info": { "title": "Arguments", "version": "1" },
            "paths": { "/{userId}": { "get": {
                "parameters": parameters,
                "responses": { "204": { "description": "Done" } }
            } } }
        });
        let api = openapi::parse(&document.to_string()).expect("a valid document").api;
        let mut names = Scope::new(Language::Ruby);
        let arguments: Vec<_> = api.operations[0]
            .parameters
            .iter()
            .map(|parameter| argument(parameter, &mut names).ok().map(|name| name.to_string()))
            .collect();
        let arguments: Vec<_> = arguments.iter().map(Option::as_deref).collect();
        assert_eq!(arguments, [Some("user_id"), Some("limit"), None, None, None]);
    }
}
