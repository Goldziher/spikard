//! Generated and scaffolded apps listen on the loopback address unless `HOST` names another one.

#[path = "support/cases.rs"]
mod cases;

use cases::{read_tree, reset, run_cli};
use spikard_cli::init::{InitEngine, InitRequest};
use spikard_cli::operations::{Language, SpecInput};
use std::path::{Path, PathBuf};
use tempfile::tempdir;

const LOOPBACK: &str = "127.0.0.1";
const EVERY_INTERFACE: &str = "0.0.0.0";

/// Documents that say how to listen on every interface. No code of a scaffold may name that address.
const DOCUMENTS: [&str; 2] = ["README.md", "AGENTS.md"];

/// Path and content of every file of a new project.
fn scaffold(language: Language) -> Vec<(PathBuf, String)> {
    let root = Path::new("/project");
    let plan = InitEngine::plan(&InitRequest {
        project_name: "demo".to_string(),
        language: language.into(),
        project_dir: root.to_path_buf(),
        schema: None,
    })
    .expect("plan the project");
    plan.files
        .into_iter()
        .map(|file| {
            let path = file.path.strip_prefix(root).expect("a path of the project");
            (path.to_path_buf(), file.content)
        })
        .collect()
}

fn is_comment(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with('#') || line.starts_with("//")
}

#[test]
fn a_scaffolded_server_listens_on_loopback_unless_host_is_set() {
    for language in Language::ALL {
        let files = scaffold(language);
        let mut servers = 0;
        let mut documented = 0;
        for (path, content) in &files {
            let name = path.display();
            if DOCUMENTS.iter().any(|document| path == Path::new(document)) {
                assert!(content.contains("`HOST=0.0.0.0`"), "{language}: {name}");
                documented += 1;
            } else {
                assert!(!content.contains(EVERY_INTERFACE), "{language}: {name}");
                // The line that reads the variable names the default as well.
                servers += content
                    .lines()
                    .filter(|line| !is_comment(line) && line.contains("HOST") && line.contains(LOOPBACK))
                    .count();
            }
        }
        assert_eq!(servers, 1, "{language}: one place reads HOST");
        // The Elixir scaffold has no README.
        let expected = if language == Language::Elixir {
            1
        } else {
            DOCUMENTS.len()
        };
        assert_eq!(documented, expected, "{language}");
    }
}

/// Arguments of `spikard generate` for a schema of `kind` in the directory that [`reset`] creates.
const fn inputs(kind: SpecInput) -> &'static [&'static str] {
    match kind {
        SpecInput::Openapi => &["openapi.yaml"],
        SpecInput::Asyncapi => &["asyncapi.yaml"],
        SpecInput::Openrpc => &["openrpc.json"],
        SpecInput::Graphql => &["schema.graphql"],
        SpecInput::Protobuf => &["echo.proto", "--include", "proto"],
        SpecInput::Sql => &["queries.sql", "--schema", "tables.sql"],
    }
}

#[test]
fn generated_code_binds_no_other_address() {
    let directory = tempdir().expect("temp dir");
    let work = directory.path().join("work");
    reset(&work);

    let mut examined = 0;
    let mut runs = 0;
    for kind in SpecInput::ALL {
        for language in kind.languages() {
            runs += 1;
            let out = format!("out/{}/{}", language.id(), kind.id());
            let mut args = vec!["generate", kind.generator()];
            args.extend(inputs(kind));
            args.extend(["--lang", language.id(), "--out", &out]);
            let output = run_cli(&work, &args);
            assert!(
                output.status.success(),
                "{args:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );

            let files = read_tree(&work.join(&out));
            assert!(!files.is_empty(), "{args:?} wrote nothing");
            examined += files.len();
            for (path, content) in files {
                let content = String::from_utf8(content).expect("generated files are UTF-8");
                for line in content.lines().filter(|line| line.contains(EVERY_INTERFACE)) {
                    assert!(
                        is_comment(line) && line.contains("HOST=0.0.0.0"),
                        "{out}/{}: {line}",
                        path.display()
                    );
                }
            }
        }
    }
    assert!(
        examined >= runs && runs > SpecInput::ALL.len(),
        "examined only {examined} files of {runs} runs"
    );
}
