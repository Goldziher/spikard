//! The Python back end.

use super::{FieldNames, File, Inputs, Limits, Methods, Part, Profile, Streams, pattern};
use crate::escape::{Escaped, IdentifierKind, Language, Scope};
use crate::frontend::Support;
use crate::ir::{HttpMethod, MediaKind, Parameter, ParameterLocation};

pub(super) const DATACLASS: Profile = Profile {
    style: "dataclass",
    fields: FieldNames::Wire,
    limits: Limits::None,
    ..MSGSPEC
};

pub(super) const MSGSPEC: Profile = Profile {
    language: Language::Python,
    template: concat!(
        include_str!("templates/python_macros.jinja"),
        include_str!("templates/python.jinja")
    ),
    extension: "py",
    files: &[
        File::new("__init__", Part::Module),
        File::new("models", Part::Models),
        File::new("routes", Part::Routes),
        File::new("handlers", Part::Handlers),
        File::new("client", Part::Client).with_template(concat!(
            include_str!("templates/python_macros.jinja"),
            include_str!("templates/python_client.jinja")
        )),
        File::new("test_operations", Part::Tests).with_template(concat!(
            include_str!("templates/python_macros.jinja"),
            include_str!("templates/python_tests.jinja")
        )),
    ],
    style: "msgspec",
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
        HttpMethod::Delete,
    ],
    reserved_types: &[
        "Annotated",
        "Any",
        "ApiKeyConfig",
        "App",
        "AuthorizationConfig",
        "Body",
        "Cookie",
        "Header",
        "JwtConfig",
        "JwtKeySource",
        "Literal",
        "Path",
        "Query",
        "Security",
        "TYPE_CHECKING",
        "TypeAlias",
        "TypeVar",
        "UUID",
    ],
    reserved_functions: &[
        "abstractmethod",
        "api_handlers",
        "app",
        "bool",
        "bytes",
        "dataclass",
        "decode_union",
        "dict",
        "dt",
        "float",
        "int",
        "list",
        "msgspec",
        "object",
        "os",
        "register_decoder",
        "security",
        "str",
        "suppress",
    ],
    reserved_fields: &["bool", "bytes", "dict", "dt", "float", "int", "list", "msgspec", "str"],
    fields: FieldNames::Convention,
    limits: Limits::Value,
    unknown_keywords: &["uniqueItems"],
    extra_properties: false,
    lazy_references: false,
    any_union: false,
    // `msgspec` accepts no other `Literal`.
    literal: |value| value.is_string() || value.is_i64(),
    pattern: pattern::portable,
    inputs: Inputs::Arguments(argument),
    streams: Streams {
        template: include_str!("templates/python_streams.jinja"),
        files: &[
            File::new("__init__", Part::Module),
            File::new("models", Part::Models),
            File::new("routes", Part::Routes),
            File::new("handlers", Part::Handlers),
            File::new("test_channels", Part::Tests),
        ],
        reserved_types: &[],
        reserved_functions: &["app", "api_handlers"],
        is_available: false,
        has_request: true,
        has_push: true,
    },
    json_rpc: Methods {
        template: concat!(
            include_str!("templates/python_macros.jinja"),
            include_str!("templates/json_rpc/python.jinja")
        ),
        files: &[
            File::new("__init__", Part::Module),
            File::new("models", Part::Models),
            File::new("routes", Part::Routes),
            File::new("handlers", Part::Handlers),
        ],
        reserved_functions: &["logger", "logging", "models"],
    },
};

/// The runtime passes a parameter to the argument of the same name. Only a path parameter can be
/// renamed, because its name appears nowhere but in the route.
fn argument(parameter: &Parameter, names: &mut Scope) -> Result<Escaped, String> {
    match parameter.location {
        ParameterLocation::Path => Ok(names.claim(&parameter.name, IdentifierKind::Variable)),
        ParameterLocation::Header => {
            let name = names.claim(&parameter.name, IdentifierKind::Variable);
            if name.as_str().replace('_', "-").eq_ignore_ascii_case(&parameter.name) {
                Ok(name)
            } else {
                Err("the header has no matching argument name".to_owned())
            }
        }
        _ => names
            .claim_exact(&parameter.name, IdentifierKind::Variable)
            .ok_or_else(|| "its name is not a free Python identifier".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::argument;
    use crate::escape::{Language, Scope};
    use crate::frontend::openapi;

    #[test]
    fn an_argument_has_the_name_the_runtime_looks_for() {
        let parameters: Vec<_> = [
            ("userId", "path"),
            ("X-Request-Id", "header"),
            ("X--Odd", "header"),
            ("pageSize", "query"),
            ("page-size", "query"),
            ("class", "query"),
        ]
        .iter()
        .map(|(name, location)| {
            serde_json::json!({ "name": name, "in": location, "required": true, "schema": { "type": "string" } })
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
        let mut names = Scope::new(Language::Python);
        let arguments: Vec<_> = api.operations[0]
            .parameters
            .iter()
            .map(|parameter| argument(parameter, &mut names).ok().map(|name| name.to_string()))
            .collect();
        let arguments: Vec<_> = arguments.iter().map(Option::as_deref).collect();
        assert_eq!(
            arguments,
            [
                Some("user_id"),
                Some("x_request_id"),
                None,
                Some("pageSize"),
                None,
                None
            ]
        );
    }
}
