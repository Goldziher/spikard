//! `spikard generate` must work where no language toolchain is installed.

#[path = "support/schemas.rs"]
mod schemas;

use schemas::copy_schema;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::tempdir;

const LANGUAGES: [(&str, &str); 6] = [
    ("rust", "rs"),
    ("python", "py"),
    ("typescript", "ts"),
    ("ruby", "rb"),
    ("php", "php"),
    ("elixir", "ex"),
];

fn openapi_schemas() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/openapi_schemas");
    let mut schemas: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("openapi schema directory")
        .map(|entry| entry.expect("directory entry").path())
        // The command still reads documents with an OpenAPI 3.0 model. ~keep
        .filter(|path| !path.to_string_lossy().ends_with("_3_1.yaml"))
        .collect();
    schemas.sort();
    schemas
}

#[test]
fn generate_openapi_needs_no_tools_on_path() {
    let schemas = openapi_schemas();
    assert!(!schemas.is_empty(), "no OpenAPI schemas to generate from");

    let empty_path = tempdir().expect("temp dir");
    for schema in &schemas {
        for (language, _) in LANGUAGES {
            let workdir = tempdir().expect("temp dir");
            let name = schema.file_name().expect("schema file name");
            std::fs::copy(schema, workdir.path().join(name)).expect("copy schema");
            let result = Command::new(env!("CARGO_BIN_EXE_spikard"))
                .current_dir(workdir.path())
                .env("PATH", empty_path.path())
                .args(["generate", "openapi"])
                .arg(name)
                .args(["--lang", language, "--output", "generated"])
                .output()
                .expect("spikard should start");

            assert!(
                result.status.success(),
                "{language} from {}: {}",
                schema.display(),
                String::from_utf8_lossy(&result.stderr)
            );
            let files: Vec<_> = std::fs::read_dir(workdir.path().join("generated"))
                .expect("generated directory")
                .map(|entry| entry.expect("directory entry").path())
                .collect();
            assert!(files.len() >= 2, "{language}: {files:?}");
            for file in files {
                let code = std::fs::read_to_string(&file).expect("generated file");
                assert!(!code.trim().is_empty(), "{} is empty", file.display());
            }
        }
    }
}

/// Every tool the generators and the former quality gates started is replaced by a recorder.
#[cfg(unix)]
#[test]
fn generate_starts_no_process() {
    use std::os::unix::fs::PermissionsExt;

    const TOOLS: [&str; 14] = [
        "bundle", "cargo", "composer", "elixir", "mix", "node", "php", "phpstan", "pnpm", "poly", "python3", "ruby",
        "tsc", "uv",
    ];

    let bin = tempdir().expect("temp dir");
    let log = bin.path().join("started");
    for tool in TOOLS {
        let path = bin.path().join(tool);
        std::fs::write(&path, format!("#!/bin/sh\necho {tool} >> '{}'\n", log.display())).expect("write recorder");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("make recorder executable");
    }

    let workdir = tempdir().expect("temp dir");
    let schema = |name: &str| copy_schema(workdir.path(), name);
    let graphql = workdir.path().join("schema.graphql");
    std::fs::write(&graphql, "type Query {\n  hello: String!\n}\n").expect("write schema");
    let inputs = [
        ("openapi", schema("todo-api.openapi.yaml")),
        ("asyncapi", schema("chat-service.asyncapi.yaml")),
        ("jsonrpc", schema("user-api.openrpc.json")),
        ("protobuf", schema("user-service.proto")),
        ("graphql", graphql),
    ];

    for (command, schema) in &inputs {
        for (language, extension) in LANGUAGES {
            let result = Command::new(env!("CARGO_BIN_EXE_spikard"))
                .current_dir(workdir.path())
                .env("PATH", bin.path())
                .args(["generate", *command])
                .arg(schema)
                .args(["--lang", language, "--output", &format!("{command}.{extension}")])
                .output()
                .expect("spikard should start");
            assert!(
                result.status.success(),
                "{command} {language}: {}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
    }

    assert!(
        !log.exists(),
        "generate started: {}",
        std::fs::read_to_string(&log).unwrap_or_default()
    );
}
