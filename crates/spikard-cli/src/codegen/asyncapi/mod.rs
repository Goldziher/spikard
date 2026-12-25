//! Code and fixtures from an `AsyncAPI` v3 document.
//!
//! The front end and the back ends of `spikard-codegen` generate the code. The fixtures and the
//! validation still read the document with the parser in `spec_parser`.

pub mod spec_parser;

pub use spec_parser::{
    Protocol, collect_message_channels, collect_message_operations, detect_primary_protocol, extract_message_schemas,
    parse_asyncapi_schema,
};

use super::openapi::python_models;
use super::rendered::RenderedFile;
use super::{DtoConfig, TargetLanguage};
use anyhow::{Context, Result, bail};
use asyncapiv3::spec::AsyncApiV3Spec;
use spikard_codegen::backend::{Backend, Project};
use spikard_codegen::frontend::asyncapi;
use spikard_codegen::paths::output_path;
use std::path::Path;

/// Generate the models, the routes, the handlers and the tests of the channels in an `AsyncAPI` schema
/// file.
///
/// # Errors
///
/// Returns an error if the schema cannot be read, is not valid, uses a protocol that is not supported, or
/// if the language has no generator for it.
pub fn generate_project_from_asyncapi(
    schema_path: &Path,
    language: TargetLanguage,
    dto: &DtoConfig,
) -> Result<Project> {
    let backend = match language {
        TargetLanguage::Rust => Backend::Rust,
        TargetLanguage::Python => Backend::Python(python_models(dto)),
        TargetLanguage::TypeScript => Backend::TypeScript,
        TargetLanguage::Ruby => Backend::Ruby,
        TargetLanguage::Php | TargetLanguage::Elixir => {
            bail!("code for AsyncAPI channels exists for Rust, Python, TypeScript and Ruby, not for {language:?}")
        }
    };
    let text = std::fs::read_to_string(schema_path)
        .with_context(|| format!("Failed to read AsyncAPI schema from {}", schema_path.display()))?;
    let parsed = asyncapi::parse(&text)
        .with_context(|| format!("Failed to parse AsyncAPI schema from {}", schema_path.display()))?;
    Ok(backend.project(parsed)?)
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use asyncapiv3::spec::AsyncApiSpec;

    #[test]
    fn fixtures_follow_the_names_in_the_spec() {
        let names: Vec<String> = (0..12).map(|index| format!("item{index:02}")).collect();
        let message = serde_json::json!({"payload": {"type": "object", "properties": {"id": {"type": "string"}}}});
        let messages: serde_json::Map<_, _> = names.iter().map(|name| (name.clone(), message.clone())).collect();
        let channels: serde_json::Map<_, _> = names
            .iter()
            .map(|name| (name.clone(), serde_json::json!({"address": name, "messages": messages})))
            .collect();
        let AsyncApiSpec::V3_0_0(spec) = serde_json::from_value::<AsyncApiSpec>(serde_json::json!({
            "asyncapi": "3.0.0",
            "info": { "title": "Order", "version": "1.0.0" },
            "channels": channels
        }))
        .expect("valid asyncapi spec");

        let fixtures = render_fixtures(&spec, Path::new("out"), Protocol::WebSocket).expect("fixtures render");
        let paths: Vec<_> = fixtures.iter().map(|fixture| fixture.path.clone()).collect();

        assert_eq!(paths.len(), 144);
        assert!(paths.is_sorted());
    }
}
