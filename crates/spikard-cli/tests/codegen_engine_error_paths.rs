use spikard_cli::codegen::{
    CodegenEngine, CodegenOutcome, CodegenRequest, CodegenTargetKind, SchemaKind, TargetLanguage,
};
use std::path::{Path, PathBuf};
use tempfile::tempdir;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

#[test]
fn codegen_engine_rejects_unsupported_schema_target_combinations() {
    let tmp = tempdir().unwrap();
    let schema_path = tmp.path().join("schema.json");
    std::fs::write(&schema_path, "{}").unwrap();

    let request = CodegenRequest {
        schema_path,
        schema_kind: SchemaKind::OpenRpc,
        target: CodegenTargetKind::AsyncFixtures {
            output: tmp.path().to_path_buf(),
        },
        dto: None,
    };

    let err = CodegenEngine::execute(request).unwrap_err().to_string();
    assert!(err.contains("Unsupported schema/target combination"));
}

fn asyncapi_handlers(schema_path: PathBuf, language: TargetLanguage, output: &Path) -> anyhow::Result<CodegenOutcome> {
    CodegenEngine::execute(CodegenRequest {
        schema_path,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncHandlers {
            language,
            output: output.to_path_buf(),
        },
        dto: None,
    })
}

#[test]
fn the_previews_have_no_asyncapi_handlers() {
    let schema = workspace_root().join("testing_data/schemas/chat-service.asyncapi.yaml");
    for language in [TargetLanguage::Php, TargetLanguage::Elixir] {
        let tmp = tempdir().unwrap();
        let output = tmp.path().join("events");
        let error = asyncapi_handlers(schema.clone(), language, &output)
            .unwrap_err()
            .to_string();
        assert!(error.contains("Rust, Python, TypeScript and Ruby"), "{error}");
        assert!(!output.exists(), "{language:?}");
    }
}

#[test]
fn an_unknown_protocol_names_the_channel_and_writes_nothing() {
    let tmp = tempdir().unwrap();
    let output = tmp.path().join("events");
    let unknown = tmp.path().join("loft.json");
    std::fs::write(
        &unknown,
        r#"{
            "asyncapi": "3.0.0",
            "info": { "title": "Loft", "version": "1" },
            "servers": { "main": { "host": "localhost", "protocol": "carrier-pigeon" } },
            "channels": { "letters": { "address": "/letters", "messages": { "note": { "payload": { "type": "string" } } } } }
        }"#,
    )
    .unwrap();
    let kafka = workspace_root().join("testing_data/asyncapi_schemas/pubsub_kafka.json");
    for (schema, channel, protocol) in [
        (kafka, "`user.events`", "`kafka`"),
        (unknown, "`letters`", "`carrier-pigeon`"),
    ] {
        let error = asyncapi_handlers(schema, TargetLanguage::Rust, &output).unwrap_err();
        let message = format!("{error:#}");
        assert!(message.contains(channel) && message.contains(protocol), "{message}");
        assert!(!output.exists(), "{message}");
    }
}
