//! The Rust back end.

use super::{FieldNames, File, Inputs, Limits, Methods, Part, Profile, Streams};
use crate::escape::Language;
use crate::frontend::Support;
use crate::ir::{HttpMethod, MediaKind};

pub(super) const PROFILE: Profile = Profile {
    language: Language::Rust,
    template: concat!(
        include_str!("templates/rust_macros.jinja"),
        include_str!("templates/rust.jinja")
    ),
    extension: "rs",
    files: &[
        File::new("mod", Part::Module),
        File::new("models", Part::Models),
        File::new("routes", Part::Routes),
        File::new("handlers", Part::Handlers),
        File::new("client", Part::Client).with_template(concat!(
            include_str!("templates/rust_macros.jinja"),
            include_str!("templates/rust_client.jinja")
        )),
        File::new("tests", Part::Tests).with_template(concat!(
            include_str!("templates/rust_macros.jinja"),
            include_str!("templates/rust_tests.jinja")
        )),
    ],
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
        "Credentials",
        "Deserialize",
        "HandlerError",
        "HandlerResult",
        "JsonSchema",
        "Method",
        "NotImplemented",
        "RequestContext",
        "Response",
        "RouteBuilder",
        "Security",
        "Serialize",
        "StatusCode",
    ],
    reserved_functions: &[
        "api_key",
        "build_app",
        "parameter_schema",
        "refusal",
        "required",
        "security",
    ],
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
    streams: Streams {
        template: include_str!("templates/rust_streams.jinja"),
        files: &[
            File::new("mod", Part::Module),
            File::new("models", Part::Models),
            File::new("routes", Part::Routes),
            File::new("handlers", Part::Handlers),
            File::new("tests", Part::Tests),
        ],
        reserved_types: &[
            "ApiHandlers",
            "Arc",
            "ChannelSchemas",
            "Clone",
            "CloseReason",
            "Debug",
            "Duration",
            "Err",
            "Future",
            "HandlerError",
            "Handlers",
            "None",
            "Ok",
            "Option",
            "PartialEq",
            "Result",
            "Send",
            "Some",
            "SseContext",
            "SseEvent",
            "SseEventProducer",
            "SseRoute",
            "String",
            "Sync",
            "TcpListener",
            "TcpStream",
            "TestServer",
            "Value",
            "WebSocketContext",
            "WebSocketHandler",
            "WebSocketPayload",
            "WebSocketRoute",
            "WebSocketSender",
        ],
        reserved_functions: &[
            "app",
            "build_app",
            "channel_schemas",
            "connect",
            "first_event",
            "handlers",
            "models",
            "timeout",
        ],
        is_available: true,
        has_request: false,
        has_push: false,
    },
    json_rpc: Methods {
        template: concat!(
            include_str!("templates/rust_macros.jinja"),
            include_str!("templates/json_rpc/rust.jinja")
        ),
        files: &[
            File::new("mod", Part::Module),
            File::new("models", Part::Models),
            File::new("routes", Part::Routes),
            File::new("handlers", Part::Handlers),
        ],
        reserved_functions: &[],
    },
};
