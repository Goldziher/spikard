//! The committed `OpenAPI` examples are what the generator writes today.
//!
//! Each `examples/<language>/openapi/` holds a document, the generated project in `api/` and a README with
//! the command that wrote it. These tests run that command on that document, so the document, the command
//! and the generated files that the examples and the first README example show belong together.

#[path = "support/cases.rs"]
mod cases;

use cases::{read_tree, run_cli};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use tempfile::tempdir;

struct Example {
    language: &'static str,
    directory: &'static str,
    /// The file that belongs to the user.
    handlers: &'static str,
    /// The number of files the generator writes.
    files: usize,
}

const PYTHON: Example = Example {
    language: "python",
    directory: "../../examples/python/openapi",
    handlers: "handlers.py",
    files: 6,
};
const EXAMPLES: [Example; 4] = [
    PYTHON,
    Example {
        language: "ruby",
        directory: "../../examples/ruby/openapi",
        handlers: "handlers.rb",
        files: 5,
    },
    Example {
        language: "rust",
        directory: "../../examples/rust/openapi",
        handlers: "handlers.rs",
        files: 6,
    },
    Example {
        language: "typescript",
        directory: "../../examples/typescript/openapi",
        handlers: "handlers.ts",
        files: 5,
    },
];
const DOCUMENT: &str = "openapi.yaml";
const COMMAND: &str = "spikard generate openapi ";

impl Example {
    fn path(&self, name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join(self.directory).join(name)
    }

    /// The arguments of the one generator command in the README.
    fn documented_arguments(&self) -> Vec<String> {
        let readme = read(&self.path("README.md"));
        let commands: Vec<&str> = readme.lines().filter(|line| line.starts_with(COMMAND)).collect();
        assert_eq!(commands.len(), 1, "{}: commands in the README", self.language);
        commands[0].split_whitespace().skip(1).map(str::to_owned).collect()
    }

    /// What the documented command writes in an empty directory that holds only the document.
    fn generate(&self) -> BTreeMap<PathBuf, String> {
        let workdir = tempdir().expect("temp dir");
        std::fs::copy(self.path(DOCUMENT), workdir.path().join(DOCUMENT)).expect("copy the document");
        let arguments = self.documented_arguments();
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let output = run_cli(workdir.path(), &arguments);
        assert!(
            output.status.success(),
            "{}: {}",
            self.language,
            String::from_utf8_lossy(&output.stderr)
        );
        read_tree(&workdir.path().join("api"))
            .into_iter()
            .map(|(path, content)| (path, String::from_utf8(content).expect("UTF-8")))
            .collect()
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The file without the comments that mark a region for the documentation.
fn without_markers(text: &str) -> String {
    text.split_inclusive('\n')
        .filter(|line| !line.starts_with("# region:") && !line.starts_with("# endregion"))
        .collect()
}

#[test]
fn the_documented_commands_write_the_committed_projects() {
    for example in EXAMPLES {
        let language = example.language;
        let generated = example.generate();
        assert_eq!(generated.len(), example.files, "{language}: {:?}", generated.keys());

        let api = example.path("api");
        for (path, content) in &generated {
            let committed = read(&api.join(path));
            if path == Path::new(example.handlers) {
                assert_ne!(
                    &committed, content,
                    "{language}: the example has no handlers of its own"
                );
                continue;
            }
            assert_eq!(
                &committed,
                content,
                "{language}: {} is out of date; run the command of the README in {}",
                path.display(),
                example.directory
            );
        }

        // Python leaves its cache next to the modules. ~keep
        let committed: BTreeSet<PathBuf> = read_tree(&api)
            .into_keys()
            .filter(|path| !path.starts_with("__pycache__"))
            .collect();
        assert_eq!(committed, generated.into_keys().collect(), "{language}: files in api/");
    }
}

#[test]
fn the_documented_asyncapi_command_writes_the_committed_project() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/rust/asyncapi");
    let readme = read(&directory.join("README.md"));
    let command = readme
        .lines()
        .find(|line| line.starts_with("spikard generate asyncapi "))
        .expect("the command in the README");
    let workdir = tempdir().expect("temp dir");
    std::fs::copy(directory.join("asyncapi.yaml"), workdir.path().join("asyncapi.yaml")).expect("copy the document");
    let arguments: Vec<&str> = command.split_whitespace().skip(1).collect();
    let output = run_cli(workdir.path(), &arguments);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    let generated = read_tree(&workdir.path().join("api"));
    assert_eq!(generated.len(), 5, "{:?}", generated.keys());
    for (path, content) in generated {
        // The file that belongs to the user.
        if path != Path::new("handlers.rs") {
            let committed = read(&directory.join("api").join(&path));
            assert_eq!(committed.as_bytes(), content, "{} is out of date", path.display());
        }
    }
}

#[test]
fn the_first_readme_example_shows_the_handlers_as_generated() {
    let shown = without_markers(&read(&PYTHON.path("skeleton/handlers.py")));

    assert_eq!(shown, PYTHON.generate()[Path::new(PYTHON.handlers)]);
}

#[test]
fn every_language_has_the_same_document() {
    let expected = without_markers(&read(&PYTHON.path(DOCUMENT)));
    assert!(expected.contains("operationId: createOrder"), "{expected}");
    for example in EXAMPLES {
        let document = without_markers(&read(&example.path(DOCUMENT)));
        assert_eq!(document, expected, "{}", example.language);
    }
}
