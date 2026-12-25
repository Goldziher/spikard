//! The files that `spikard generate` writes for every guaranteed combination of input and language.
//!
//! ADR 0032 guarantees four inputs in four languages. The snapshots of a cell are in
//! `tests/fixtures/matrix/<input>/<language>`, one directory for every document. After an intended
//! change, rewrite them with
//! `SPIKARD_UPDATE_SNAPSHOTS=1 cargo test -p spikard-codegen --test matrix_snapshots` and review the diff.
//!
//! To add an input, add it to [`INPUTS`] with its front end and documents that reach every line of its
//! templates. `tests/documents` has documents for the lines that those in `testing_data` do not reach.
//! `openapi_backends` compares the projects with credentials, because the tests of the packages read
//! them. `openrpc_backends` compares the previews of JSON-RPC.

mod golden;

use std::collections::BTreeSet;
use std::path::Path;

use golden::{Files, UPDATE_VARIABLE, assert_tree, differences, document_name, read, tree, update};
use spikard_codegen::backend::{Backend, PythonModels};
use spikard_codegen::error::CodegenError;
use spikard_codegen::frontend::{Parsed, asyncapi, openapi, openrpc};
use spikard_codegen::ir::SpecFormat;

const DIRECTORY: &str = "tests/fixtures/matrix";
const GUARANTEED_CELLS: usize = 16;

/// A kind of document, and how it becomes a project.
struct Input {
    name: &'static str,
    format: SpecFormat,
    /// How the version of each of the documents starts.
    version: &'static str,
    parse: fn(&str) -> Result<Parsed, CodegenError>,
    documents: &'static [&'static str],
}

const INPUTS: &[Input] = &[
    Input {
        name: "openapi_3_0",
        format: SpecFormat::OpenApi,
        version: "3.0.",
        parse: openapi::parse,
        documents: &[
            "../../testing_data/openapi_schemas/constructs_3_0.yaml",
            "../../testing_data/openapi_schemas/user_crud.yaml",
            "tests/documents/answers_only_3_0.yaml",
            "tests/documents/inputs_only_3_0.yaml",
        ],
    },
    Input {
        name: "openapi_3_1",
        format: SpecFormat::OpenApi,
        version: "3.1.",
        parse: openapi::parse,
        documents: &[
            "../../testing_data/openapi_schemas/constructs_3_1.yaml",
            "../../testing_data/openapi_schemas/reference_3_1.yaml",
            "../../testing_data/openapi_schemas/unions_3_1.yaml",
            "tests/documents/branches_3_1.yaml",
            "tests/documents/no_operations_3_1.yaml",
        ],
    },
    Input {
        name: "asyncapi_3_0",
        format: SpecFormat::AsyncApi,
        version: "3.0.",
        parse: asyncapi::parse,
        documents: &[
            "../../testing_data/asyncapi_schemas/sse_events.yaml",
            "../../testing_data/asyncapi_schemas/websocket_chat.json",
        ],
    },
    Input {
        name: "openrpc",
        format: SpecFormat::OpenRpc,
        version: "1.3.",
        parse: openrpc::parse,
        documents: &[
            "../../testing_data/openrpc_schemas/calculator.json",
            "../../testing_data/openrpc_schemas/user_service.json",
        ],
    },
];

/// A guaranteed language, and its back ends by the directory of their snapshots.
struct Language {
    name: &'static str,
    backends: &'static [(&'static str, Backend)],
}

const RUST: Language = Language {
    name: "rust",
    backends: &[("rust", Backend::Rust)],
};
const PYTHON: Language = Language {
    name: "python",
    backends: &[
        ("python/dataclass", Backend::Python(PythonModels::Dataclass)),
        ("python/msgspec", Backend::Python(PythonModels::Msgspec)),
    ],
};
const TYPESCRIPT: Language = Language {
    name: "typescript",
    backends: &[("typescript", Backend::TypeScript)],
};
const RUBY: Language = Language {
    name: "ruby",
    backends: &[("ruby", Backend::Ruby)],
};
const LANGUAGES: [Language; 4] = [RUST, PYTHON, TYPESCRIPT, RUBY];

impl Input {
    /// The files that `backend` generates for one of the documents.
    fn files(&self, backend: Backend, document: &str) -> Files {
        let parsed = (self.parse)(&read(document)).unwrap_or_else(|error| panic!("{document}: {error}"));
        let source = &parsed.api.source;
        assert_eq!(source.format, self.format, "{document}");
        assert!(
            source.version.starts_with(self.version),
            "{document} is no {} document",
            self.name
        );
        let project = backend
            .project(parsed)
            .unwrap_or_else(|error| panic!("{document} in {backend:?}: {error}"));
        let mut files = Files::new();
        for file in project.files {
            let name = format!("{}.{}.txt", file.name, file.extension);
            assert!(
                !file.code.trim().is_empty(),
                "{document} in {backend:?}: {name} is empty"
            );
            assert_eq!(files.insert(name.clone(), file.code), None, "{name} is written twice");
        }
        assert!(!files.is_empty(), "{document} in {backend:?}: no file");
        files
    }
}

/// Compare the cells of `language` with their snapshots.
fn assert_cells(language: &Language) {
    for input in INPUTS {
        let mut cell = Files::new();
        for (directory, backend) in language.backends {
            // Below the directory of the language, there is one for each of several back ends.
            let style = directory.strip_prefix(language.name).expect("the name of the language");
            let style = style
                .strip_prefix('/')
                .map_or_else(String::new, |style| format!("{style}/"));
            for document in input.documents {
                for (name, code) in input.files(*backend, document) {
                    cell.insert(format!("{style}{}/{name}", document_name(document)), code);
                }
            }
        }
        assert_tree(&format!("{DIRECTORY}/{}/{}", input.name, language.name), &cell);
    }
}

#[test]
fn the_rust_projects_match_their_snapshots() {
    assert_cells(&RUST);
}

#[test]
fn the_python_projects_match_their_snapshots() {
    assert_cells(&PYTHON);
}

#[test]
fn the_typescript_projects_match_their_snapshots() {
    assert_cells(&TYPESCRIPT);
}

#[test]
fn the_ruby_projects_match_their_snapshots() {
    assert_cells(&RUBY);
}

/// The other tests visit the cells that they know. This one counts what is committed.
#[test]
fn every_guaranteed_cell_has_snapshots() {
    let expected: BTreeSet<String> = INPUTS
        .iter()
        .flat_map(|input| {
            LANGUAGES
                .iter()
                .map(move |language| format!("{}/{}", input.name, language.name))
        })
        .collect();
    assert_eq!(expected.len(), GUARANTEED_CELLS);

    if std::env::var_os(UPDATE_VARIABLE).is_some() {
        // The other tests are writing the files.
        return;
    }
    let committed: BTreeSet<String> = tree(&Path::new(env!("CARGO_MANIFEST_DIR")).join(DIRECTORY))
        .iter()
        .map(|path| path.splitn(3, '/').take(2).collect::<Vec<_>>().join("/"))
        .collect();
    assert_eq!(committed, expected, "the cells with at least one file");
}

/// The comparison itself: one other character, a missing file and a file too many are differences.
#[test]
fn a_change_of_one_character_is_reported_for_every_back_end() {
    let backends = || LANGUAGES.iter().flat_map(|language| language.backends);
    for (input, (name, backend)) in INPUTS
        .iter()
        .flat_map(|input| backends().map(move |backend| (input, backend)))
    {
        let directory = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("matrix_snapshots")
            .join(input.name)
            .join(name);
        let document = input.documents.first().expect("a document");
        let files = input.files(*backend, document);
        update(&directory, &files);
        assert_eq!(differences(&directory, &files), Vec::<String>::new());

        for (file, code) in &files {
            let (start, last) = code.trim_end().char_indices().last().expect("some code");
            let mut changed = code.clone();
            changed.replace_range(start..start + last.len_utf8(), if last == 'x' { "y" } else { "x" });
            let mut other = files.clone();
            other.insert(file.clone(), changed);
            let line = code.trim_end().lines().count();
            assert_eq!(
                differences(&directory, &other),
                [format!("{file}: differs from line {line}")]
            );
        }

        let mut more = files.clone();
        more.insert("added.txt".to_owned(), "text\n".to_owned());
        assert_eq!(differences(&directory, &more), ["added.txt: has no snapshot"]);
        update(&directory, &more);
        assert_eq!(differences(&directory, &files), ["added.txt: is not generated"]);
        update(&directory, &files);
        assert_eq!(differences(&directory, &files), Vec::<String>::new());
    }
}

#[test]
#[should_panic(expected = "no file was generated")]
fn a_cell_without_files_fails() {
    assert_tree("tests/fixtures/matrix/openapi_3_1/rust", &Files::new());
}
