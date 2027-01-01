//! The PHP and Elixir generators over the escaping corpus of `spikard-codegen`.
//!
//! Each corpus document and its twin with plain words are generated. The parser of the language has
//! to accept both, and to find the same declarations in them. The back ends of the other languages
//! are compared in the `escape_corpus` test of `spikard-codegen`.
//!
//! This needs `php` and `elixir` on the `PATH`. A missing one is a failure.

#[path = "../../spikard-codegen/tests/corpus/twin.rs"]
mod twin;

use serde_json::Value;
use spikard_cli::codegen::{DtoConfig, TargetLanguage, generate_from_openapi, generate_project_from_openapi};
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::tempdir;

const CORPUS: [&str; 3] = [
    "corpus_punctuation.json",
    "corpus_reserved_words.json",
    "corpus_text.json",
];

fn codegen_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../spikard-codegen")
}

fn document(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testing_data/openapi_schemas")
        .join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    serde_json::from_str(&text).expect("a JSON document")
}

/// The single file and every file of the project.
fn generate(language: TargetLanguage, document: &Value) -> Vec<String> {
    let directory = tempdir().expect("temp dir");
    let path = directory.path().join("openapi.json");
    std::fs::write(&path, document.to_string()).expect("write the document");
    let dto = DtoConfig::default();
    let single = generate_from_openapi(&path, language, &dto).expect("generated code");
    let project = generate_project_from_openapi(&path, language, &dto).expect("a generated project");
    std::iter::once(single.code)
        .chain(project.files.into_iter().map(|file| file.code))
        .collect()
}

/// What the parser of the language finds in each source.
fn skeletons(program: &str, extension: &str, directory: &str, sources: &[String]) -> Result<Vec<Vec<String>>, String> {
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("corpus_production")
        .join(extension)
        .join(directory);
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let script = if program == "php" {
        "skeleton.php"
    } else {
        "skeleton.exs"
    };
    let mut command = Command::new(program);
    command.arg(codegen_dir().join("tests/corpus").join(script));
    for (index, source) in sources.iter().enumerate() {
        let path = directory.join(format!("source{index}.{extension}"));
        std::fs::write(&path, source).map_err(|error| error.to_string())?;
        command.arg(path);
    }
    let output = command
        .output()
        .map_err(|error| format!("{program} is needed to check the generated source: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned() + &String::from_utf8_lossy(&output.stdout));
    }
    serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())
}

fn check(language: TargetLanguage, program: &str, extension: &str, injected: &str) {
    for name in CORPUS {
        let corpus = document(name);
        let sources = generate(language, &corpus);
        let parse = |directory: &str, sources: &[String]| {
            skeletons(program, extension, &format!("{name}/{directory}"), sources)
                .unwrap_or_else(|error| panic!("{language:?} {name}: {error}"))
        };
        let found = parse("corpus", &sources);
        let expected = parse("twin", &generate(language, &twin::twin(&corpus)));
        assert_eq!(found.len(), expected.len(), "{language:?} {name}");
        for (index, (found, expected)) in found.iter().zip(&expected).enumerate() {
            assert_eq!(found, expected, "{language:?} {name}: source {index}");
        }

        // The comparison must notice source that escaped from its context.
        let tampered = parse("tampered", &[format!("{}{injected}", sources[0])]);
        assert_ne!(
            tampered[0], expected[0],
            "{language:?} {name} accepted an injected declaration"
        );
    }
}

#[test]
fn php_generator_declares_only_what_the_spec_does() {
    check(TargetLanguage::Php, "php", "php", "\nclass Injected {}\n");
}

#[test]
fn elixir_generator_declares_only_what_the_spec_does() {
    check(TargetLanguage::Elixir, "elixir", "ex", "\ndefmodule Injected do\nend\n");
}
