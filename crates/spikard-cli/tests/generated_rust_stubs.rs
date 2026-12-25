//! Generated Rust reports what the user has not written as an error; it does not panic.

#[path = "support/cases.rs"]
mod cases;

use cases::{read_tree, reset, run_cli};
use tempfile::tempdir;

const PANICS: [&str; 4] = ["unreachable!", "todo!", "unimplemented!", "panic!"];

/// Every command that writes Rust.
const COMMANDS: [&[&str]; 7] = [
    &[
        "generate",
        "openapi",
        "openapi.yaml",
        "--lang",
        "rust",
        "--output",
        "out",
    ],
    &[
        "generate",
        "asyncapi",
        "asyncapi.yaml",
        "--lang",
        "rust",
        "--output",
        "out/handlers.rs",
    ],
    &[
        "generate",
        "jsonrpc",
        "openrpc.json",
        "--lang",
        "rust",
        "--output",
        "out/rpc.rs",
    ],
    &[
        "generate",
        "graphql",
        "schema.graphql",
        "--lang",
        "rust",
        "--output",
        "out/graphql.rs",
    ],
    &[
        "generate",
        "protobuf",
        "echo.proto",
        "--lang",
        "rust",
        "--include",
        "proto",
        "--output",
        "out/echo.rs",
    ],
    &[
        "generate",
        "sql",
        "queries.sql",
        "--schema",
        "tables.sql",
        "--lang",
        "rust",
        "--output",
        "out",
    ],
    &[
        "testing",
        "asyncapi",
        "test-app",
        "asyncapi.yaml",
        "--lang",
        "rust",
        "--output",
        "out/app.rs",
    ],
];

#[test]
fn no_generator_writes_a_panic_into_rust() {
    let dir = tempdir().expect("temp dir");
    let workdir = dir.path().join("work");
    for command in COMMANDS {
        reset(&workdir);
        std::fs::create_dir(workdir.join("out")).expect("output directory");
        let output = run_cli(&workdir, command);
        assert!(
            output.status.success(),
            "{command:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let files: Vec<_> = read_tree(&workdir)
            .into_iter()
            .filter(|(path, _)| path.extension().is_some_and(|extension| extension == "rs"))
            .collect();
        assert!(!files.is_empty(), "{command:?} wrote no Rust");
        for (path, content) in files {
            let code = String::from_utf8(content).expect("UTF-8");
            for panic in PANICS {
                assert!(
                    !code.contains(panic),
                    "{command:?} writes `{panic}` into {}",
                    path.display()
                );
            }
        }
    }
}

#[test]
fn the_graphql_help_calls_the_generator_a_preview() {
    let dir = tempdir().expect("temp dir");
    for arguments in [&["generate", "--help"][..], &["generate", "graphql", "--help"]] {
        let output = run_cli(dir.path(), arguments);
        let help = String::from_utf8_lossy(&output.stdout)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(help.contains("preview"), "{arguments:?}: {help}");
        assert!(help.contains("outside the stability policy"), "{arguments:?}: {help}");
    }
}
