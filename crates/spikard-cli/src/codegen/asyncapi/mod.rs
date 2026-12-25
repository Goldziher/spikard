//! `AsyncAPI` v3 specification parsing and code generation
//!
//! This module orchestrates `AsyncAPI` spec parsing and code generation across
//! multiple languages. The actual generation logic is delegated to language-specific
//! generators in the `generators/` module.
//!
//! `AsyncAPI` is the standard for describing event-driven APIs, similar to
//! how `OpenAPI` describes REST APIs.

pub mod generators;
pub mod spec_parser;

pub use generators::{
    AsyncApiGenerator, ChannelInfo, ChannelMessage, ElixirAsyncApiGenerator, PhpAsyncApiGenerator,
    PythonAsyncApiGenerator, RubyAsyncApiGenerator, RustAsyncApiGenerator, TypeScriptAsyncApiGenerator,
};
pub use spec_parser::{
    Protocol, collect_channel_operations, collect_message_channels, collect_message_operations,
    detect_primary_protocol, extract_message_schemas, parse_asyncapi_schema, resolve_message_from_ref,
};

use super::rendered::RenderedFile;
use anyhow::{Context, Result, bail};
use asyncapiv3::spec::AsyncApiV3Spec;
use spikard_codegen::paths::output_path;
use std::path::Path;

/// Render one JSON fixture below `output_dir` for each message type
///
/// # Errors
///
/// Returns an error if a message schema cannot be resolved or serialized.
pub fn render_fixtures(spec: &AsyncApiV3Spec, output_dir: &Path, protocol: Protocol) -> Result<Vec<RenderedFile>> {
    let schemas = extract_message_schemas(spec)?;
    let (message_channels, alias_map) = collect_message_channels(spec);
    let message_operations = collect_message_operations(spec, &alias_map);

    if schemas.is_empty() {
        tracing::warn!("No message schemas found in AsyncAPI spec");
        return Ok(Vec::new());
    }

    let subdir = match protocol {
        Protocol::WebSocket => "websockets",
        Protocol::Sse => "sse",
        Protocol::Http => "http",
        _ => "asyncapi",
    };

    let target_dir = output_dir.join(subdir);
    let mut fixtures = Vec::new();

    for (message_name, definition) in &schemas {
        let channel = message_channels.get(message_name).cloned();
        let operations = message_operations
            .get(message_name)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|meta| {
                serde_json::json!({
                    "name": meta.name,
                    "action": meta.action,
                    "replies": meta.replies,
                })
            })
            .collect::<Vec<_>>();
        let fixture = serde_json::json!({
            "name": message_name,
            "description": format!("Test fixture for {message_name} message"),
            "protocol": protocol.as_str(),
            "channel": channel,
            "schema": definition.schema,
            "examples": definition.examples,
            "operations": operations,
        });

        let fixture_json = serde_json::to_string_pretty(&fixture).context("Failed to serialize fixture to JSON")?;

        fixtures.push(RenderedFile::json_object(
            output_path(&target_dir, message_name, "json"),
            format!("{} fixture", protocol.as_str()),
            &fixture_json,
        ));
    }

    Ok(fixtures)
}

/// Extract channel information from `AsyncAPI` spec for code generation
///
/// # Errors
///
/// Returns an error if a referenced message or schema cannot be resolved.
pub fn extract_channel_info(spec: &AsyncApiV3Spec) -> Result<Vec<ChannelInfo>> {
    use asyncapiv3::spec::common::Either;

    let mut channels = Vec::new();
    let operation_map = collect_channel_operations(spec);
    let message_schemas = extract_message_schemas(spec)?;
    let (_message_channels, alias_map) = collect_message_channels(spec);

    for (channel_path, channel_ref_or) in spec_parser::by_name(&spec.channels) {
        match channel_ref_or {
            Either::Right(channel) => {
                let declared = spec_parser::by_name(&channel.messages);
                let messages: Vec<String> = declared.keys().copied().cloned().collect();
                let slug = channel_path.trim_start_matches('/').replace('/', "_");
                let message_definitions = declared
                    .into_iter()
                    .map(|(message_name, message_ref_or)| {
                        let inline_key = format!("{slug}_{message_name}");
                        let schema_name = match message_ref_or {
                            Either::Right(_) => inline_key,
                            Either::Left(reference) => alias_map
                                .get(&inline_key)
                                .cloned()
                                .or_else(|| resolve_message_from_ref(&reference.reference))
                                .unwrap_or_else(|| inline_key.clone()),
                        };
                        let definition = message_schemas.get(&schema_name);

                        ChannelMessage {
                            name: message_name.clone(),
                            schema_name,
                            schema: definition.map(|definition| definition.schema.clone()),
                        }
                    })
                    .collect();
                let raw_path = channel.address.clone().unwrap_or_else(|| channel_path.clone());
                let normalized_path = if raw_path.starts_with('/') {
                    raw_path
                } else {
                    format!("/{raw_path}")
                };
                let _operations = operation_map.get(&normalized_path).cloned().unwrap_or_default();

                channels.push(ChannelInfo {
                    name: channel_path.trim_start_matches('/').replace('/', "_"),
                    path: normalized_path,
                    messages,
                    message_definitions,
                });
            }
            Either::Left(_reference) => {
                tracing::debug!("Skipping channel reference: {}", channel_path);
            }
        }
    }

    Ok(channels)
}

/// Generate Python test application from `AsyncAPI` spec
///
/// # Errors
///
/// Returns an error if the generator does not support a construct of the schema.
pub fn generate_python_test_app(spec: &AsyncApiV3Spec, protocol: Protocol) -> Result<String> {
    let channels = extract_channel_info(spec)?;
    let protocol_str = match protocol {
        Protocol::WebSocket => "websocket",
        Protocol::Sse => "sse",
        other => bail!("Unsupported protocol for Python test app: {other:?}"),
    };

    let generator = PythonAsyncApiGenerator;
    generator.generate_test_app(&channels, protocol_str)
}

/// Generate Node.js test application from `AsyncAPI` spec
///
/// # Errors
///
/// Returns an error if the generator does not support a construct of the schema.
pub fn generate_nodejs_test_app(spec: &AsyncApiV3Spec, protocol: Protocol) -> Result<String> {
    let channels = extract_channel_info(spec)?;
    let protocol_str = match protocol {
        Protocol::WebSocket => "websocket",
        Protocol::Sse => "sse",
        other => bail!("Unsupported protocol for TypeScript test app: {other:?}"),
    };

    let generator = TypeScriptAsyncApiGenerator;
    generator.generate_test_app(&channels, protocol_str)
}

/// Generate Ruby test application from `AsyncAPI` spec
///
/// # Errors
///
/// Returns an error if the generator does not support a construct of the schema.
pub fn generate_ruby_test_app(spec: &AsyncApiV3Spec, protocol: Protocol) -> Result<String> {
    let channels = extract_channel_info(spec)?;
    let protocol_str = match protocol {
        Protocol::WebSocket => "websocket",
        Protocol::Sse => "sse",
        other => bail!("Unsupported protocol for Ruby test app: {other:?}"),
    };

    let generator = RubyAsyncApiGenerator;
    generator.generate_test_app(&channels, protocol_str)
}

/// Generate PHP test application from `AsyncAPI` spec
///
/// # Errors
///
/// Returns an error if the generator does not support a construct of the schema.
pub fn generate_php_test_app(spec: &AsyncApiV3Spec, protocol: Protocol) -> Result<String> {
    let channels = extract_channel_info(spec)?;
    let protocol_str = match protocol {
        Protocol::WebSocket => "websocket",
        Protocol::Sse => "sse",
        other => bail!("Unsupported protocol for PHP test app: {other:?}"),
    };

    let generator = PhpAsyncApiGenerator;
    generator.generate_test_app(&channels, protocol_str)
}

/// Generate Rust test application from `AsyncAPI` spec
///
/// # Errors
///
/// Returns an error if the generator does not support a construct of the schema.
pub fn generate_rust_test_app(spec: &AsyncApiV3Spec, protocol: Protocol) -> Result<String> {
    let channels = extract_channel_info(spec)?;
    let protocol_str = match protocol {
        Protocol::WebSocket => "websocket",
        Protocol::Sse => "sse",
        other => bail!("Unsupported protocol for Rust test app: {other:?}"),
    };

    let generator = RustAsyncApiGenerator;
    generator.generate_test_app(&channels, protocol_str)
}

/// Generate Elixir test application from `AsyncAPI` spec
///
/// # Errors
///
/// Returns an error if the generator does not support a construct of the schema.
pub fn generate_elixir_test_app(spec: &AsyncApiV3Spec, protocol: Protocol) -> Result<String> {
    let channels = extract_channel_info(spec)?;
    let protocol_str = match protocol {
        Protocol::WebSocket => "websocket",
        Protocol::Sse => "sse",
        other => bail!("Unsupported protocol for Elixir test app: {other:?}"),
    };

    let generator = ElixirAsyncApiGenerator;
    generator.generate_test_app(&channels, protocol_str)
}

/// Generate Python handler scaffolding from `AsyncAPI` spec
///
/// # Errors
///
/// Returns an error if the generator does not support a construct of the schema.
pub fn generate_python_handler_app(spec: &AsyncApiV3Spec, protocol: Protocol) -> Result<String> {
    let channels = extract_channel_info(spec)?;
    let protocol_str = match protocol {
        Protocol::WebSocket => "websocket",
        Protocol::Sse => "sse",
        other => bail!("Unsupported protocol for Python handler generation: {other:?}"),
    };

    let generator = PythonAsyncApiGenerator;
    generator.generate_handler_app(&channels, protocol_str)
}

/// Generate Node.js handler scaffolding from `AsyncAPI` spec
///
/// # Errors
///
/// Returns an error if the generator does not support a construct of the schema.
pub fn generate_nodejs_handler_app(spec: &AsyncApiV3Spec, protocol: Protocol) -> Result<String> {
    let channels = extract_channel_info(spec)?;
    let protocol_str = match protocol {
        Protocol::WebSocket => "websocket",
        Protocol::Sse => "sse",
        other => bail!("Unsupported protocol for TypeScript handler generation: {other:?}"),
    };

    let generator = TypeScriptAsyncApiGenerator;
    generator.generate_handler_app(&channels, protocol_str)
}

/// Generate Ruby handler scaffolding from `AsyncAPI` spec
///
/// # Errors
///
/// Returns an error if the generator does not support a construct of the schema.
pub fn generate_ruby_handler_app(spec: &AsyncApiV3Spec, protocol: Protocol) -> Result<String> {
    let channels = extract_channel_info(spec)?;
    let protocol_str = match protocol {
        Protocol::WebSocket => "websocket",
        Protocol::Sse => "sse",
        other => bail!("Unsupported protocol for Ruby handler generation: {other:?}"),
    };

    let generator = RubyAsyncApiGenerator;
    generator.generate_handler_app(&channels, protocol_str)
}

/// Generate Rust handler scaffolding from `AsyncAPI` spec
///
/// # Errors
///
/// Returns an error if the generator does not support a construct of the schema.
pub fn generate_rust_handler_app(spec: &AsyncApiV3Spec, protocol: Protocol) -> Result<String> {
    let channels = extract_channel_info(spec)?;
    let protocol_str = match protocol {
        Protocol::WebSocket => "websocket",
        Protocol::Sse => "sse",
        other => bail!("Unsupported protocol for Rust handler generation: {other:?}"),
    };

    let generator = RustAsyncApiGenerator;
    generator.generate_handler_app(&channels, protocol_str)
}

/// Generate PHP handler scaffolding from `AsyncAPI` spec
///
/// # Errors
///
/// Returns an error if the generator does not support a construct of the schema.
pub fn generate_php_handler_app(spec: &AsyncApiV3Spec, protocol: Protocol) -> Result<String> {
    let channels = extract_channel_info(spec)?;
    let protocol_str = match protocol {
        Protocol::WebSocket => "websocket",
        Protocol::Sse => "sse",
        other => bail!("Unsupported protocol for PHP handler generation: {other:?}"),
    };

    let generator = PhpAsyncApiGenerator;
    generator.generate_handler_app(&channels, protocol_str)
}

/// Generate Elixir handler scaffolding from `AsyncAPI` spec
///
/// # Errors
///
/// Returns an error if the generator does not support a construct of the schema.
pub fn generate_elixir_handler_app(spec: &AsyncApiV3Spec, protocol: Protocol) -> Result<String> {
    let channels = extract_channel_info(spec)?;
    let protocol_str = match protocol {
        Protocol::WebSocket => "websocket",
        Protocol::Sse => "sse",
        other => bail!("Unsupported protocol for Elixir handler generation: {other:?}"),
    };

    let generator = ElixirAsyncApiGenerator;
    generator.generate_handler_app(&channels, protocol_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use asyncapiv3::spec::AsyncApiSpec;

    #[test]
    fn test_protocol_detection() {
        assert_eq!(Protocol::from_protocol_string("ws"), Protocol::WebSocket);
        assert_eq!(Protocol::from_protocol_string("wss"), Protocol::WebSocket);
        assert_eq!(Protocol::from_protocol_string("websocket"), Protocol::WebSocket);
        assert_eq!(Protocol::from_protocol_string("sse"), Protocol::Sse);
        assert_eq!(Protocol::from_protocol_string("server-sent-events"), Protocol::Sse);
        assert_eq!(Protocol::from_protocol_string("http"), Protocol::Http);
        assert_eq!(Protocol::from_protocol_string("https"), Protocol::Http);
        assert_eq!(Protocol::from_protocol_string("kafka"), Protocol::Kafka);
        assert_eq!(Protocol::from_protocol_string("unknown"), Protocol::Other);
    }

    /// Every map of the parsed spec has a random order, so one lucky run out of many proves nothing.
    #[test]
    fn output_follows_the_names_in_the_spec() {
        let names: Vec<String> = (0..12).map(|index| format!("item{index:02}")).collect();
        let message = serde_json::json!({"payload": {"type": "object", "properties": {"id": {"type": "string"}}}});
        let messages: serde_json::Map<_, _> = names.iter().map(|name| (name.clone(), message.clone())).collect();
        let channels: serde_json::Map<_, _> = names
            .iter()
            .map(|name| (name.clone(), serde_json::json!({"address": name, "messages": messages})))
            .collect();
        let spec_value = serde_json::json!({
            "asyncapi": "3.0.0",
            "info": { "title": "Order", "version": "1.0.0" },
            "channels": channels
        });
        let AsyncApiSpec::V3_0_0(spec) =
            serde_json::from_value::<AsyncApiSpec>(spec_value).expect("valid asyncapi spec");

        let channels = extract_channel_info(&spec).expect("channel extraction should succeed");
        let found: Vec<_> = channels.iter().map(|channel| channel.name.clone()).collect();
        assert_eq!(found, names);
        assert_eq!(channels[0].messages, names);

        let fixtures = render_fixtures(&spec, Path::new("out"), Protocol::WebSocket).expect("fixtures render");
        let paths: Vec<_> = fixtures.iter().map(|fixture| fixture.path.clone()).collect();
        assert_eq!(paths.len(), 144);
        assert!(paths.is_sorted());
    }

    #[test]
    fn test_extract_channel_info_includes_message_definitions() {
        let spec_value = serde_json::json!({
            "asyncapi": "3.0.0",
            "info": { "title": "Chat API", "version": "1.0.0" },
            "servers": {
                "primary": { "host": "ws.example.com", "protocol": "ws" }
            },
            "channels": {
                "chat": {
                    "address": "/chat",
                    "messages": {
                        "chatEvent": {
                            "payload": {
                                "type": "object",
                                "properties": {
                                    "type": { "const": "chatEvent", "type": "string" },
                                    "body": { "type": "string" }
                                },
                                "required": ["type", "body"]
                            }
                        }
                    }
                }
            }
        });

        let spec = match serde_json::from_value::<AsyncApiSpec>(spec_value).expect("valid asyncapi spec") {
            AsyncApiSpec::V3_0_0(v3) => v3,
        };

        let channels = extract_channel_info(&spec).expect("channel extraction should succeed");
        assert_eq!(channels.len(), 1);
        assert_eq!(channels[0].messages, vec!["chatEvent"]);
        assert_eq!(channels[0].message_definitions.len(), 1);
        assert_eq!(channels[0].message_definitions[0].name, "chatEvent");
        assert!(channels[0].message_definitions[0].schema.is_some());
    }

    #[test]
    fn channels_and_messages_are_in_name_order() {
        let messages = |names: [&str; 3]| -> serde_json::Value {
            names
                .into_iter()
                .map(|name| (name.to_string(), serde_json::json!({ "payload": { "type": "string" } })))
                .collect::<serde_json::Map<_, _>>()
                .into()
        };
        let spec_value = serde_json::json!({
            "asyncapi": "3.0.0",
            "info": { "title": "Ordered", "version": "1.0.0" },
            "channels": {
                "zulu": { "address": "/zulu", "messages": messages(["third", "first", "second"]) },
                "alpha": { "address": "/alpha", "messages": messages(["c", "a", "b"]) },
                "mike": { "address": "/mike", "messages": messages(["y", "z", "x"]) }
            }
        });
        let AsyncApiSpec::V3_0_0(spec) =
            serde_json::from_value::<AsyncApiSpec>(spec_value).expect("valid asyncapi spec");

        let channels = extract_channel_info(&spec).expect("channel extraction should succeed");
        let order: Vec<_> = channels
            .iter()
            .map(|channel| (channel.name.as_str(), channel.messages.join(" ")))
            .collect();
        assert_eq!(
            order,
            [
                ("alpha", "a b c".to_string()),
                ("mike", "x y z".to_string()),
                ("zulu", "first second third".to_string()),
            ]
        );
    }
}
