//! Two processes generate the same bytes, on every platform.
//!
//! `fixtures/generated_files.txt` has the path, the number of lines and a hash of every file. CI
//! compares it on Linux, macOS and Windows. After an intended change, rewrite it with
//! `SPIKARD_UPDATE_SNAPSHOTS=1 cargo test -p spikard-cli --test determinism` and review the paths.

#[path = "support/cases.rs"]
mod cases;

use cases::{read_tree, run_cli};
use spikard_cli::repository_tools;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use tempfile::tempdir;

const UPDATE_VARIABLE: &str = "SPIKARD_UPDATE_SNAPSHOTS";

const LANGUAGES: [&str; 6] = ["python", "typescript", "rust", "ruby", "php", "elixir"];

/// Specifications of the repository whose maps have several entries.
const SPECIFICATIONS: [&str; 7] = [
    "openapi_schemas/constructs_3_0.yaml",
    "openapi_schemas/reference_3_1.yaml",
    "schemas/todo-api.openapi.yaml",
    "schemas/chat-service.asyncapi.yaml",
    "schemas/events-stream.asyncapi.yaml",
    "schemas/user-api.openrpc.json",
    "schemas/user-service.proto",
];

const GRAPHQL: &str = "\
type Query {
  user(id: ID!): User
  posts(limit: Int, role: Role): [Post!]!
}

type Mutation {
  addPost(input: NewPost!): Post!
}

type User {
  id: ID!
  name: String!
  role: Role!
}

type Post {
  id: ID!
  author: User!
  title: String!
}

input NewPost {
  title: String!
  tags: [String!]
}

enum Role {
  ADMIN
  READER
}
";

const TABLES: &str = "\
CREATE TABLE users (id BIGSERIAL PRIMARY KEY, email TEXT NOT NULL, name TEXT);
CREATE TABLE posts (id BIGSERIAL PRIMARY KEY, author BIGINT NOT NULL, title TEXT NOT NULL);
";

const QUERIES: &str = "\
-- @name GetUser
-- @returns :one
-- @http GET /users/{id}
SELECT id, email, name FROM users WHERE id = $1;

-- @name ListPosts
-- @returns :many
-- @http GET /posts
SELECT id, author, title FROM posts;
";

/// A text of the repository with the line endings that the repository stores.
fn text(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
        .replace("\r\n", "\n")
}

fn write_inputs(work: &Path) {
    let testing_data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data");
    for specification in SPECIFICATIONS {
        let (_, name) = specification.split_once('/').expect("a file in a directory");
        std::fs::write(work.join(name), text(&testing_data.join(specification))).expect("write specification");
    }
    for (name, content) in [
        ("spikard.toml", ""),
        ("schema.graphql", GRAPHQL),
        ("tables.sql", TABLES),
        ("queries.sql", QUERIES),
    ] {
        std::fs::write(work.join(name), content).expect("write input");
    }
}

fn words(line: &str) -> Vec<String> {
    line.split(' ').map(ToOwned::to_owned).collect()
}

/// The arguments of every run: each protocol and preview in each language it is generated for.
fn runs() -> Vec<Vec<String>> {
    let mut runs = Vec::new();
    for language in LANGUAGES {
        // The document model of the previews is OpenAPI 3.0.
        let openapi = if matches!(language, "php" | "elixir") {
            "generate openapi todo-api.openapi.yaml"
        } else {
            "generate openapi reference_3_1.yaml"
        };
        if !matches!(language, "php" | "elixir") {
            // The guaranteed matrix has OpenAPI 3.0 besides 3.1.
            runs.push(words(&format!(
                "generate openapi constructs_3_0.yaml --lang {language} --out openapi-3.0/{language}"
            )));
            for specification in ["chat-service", "events-stream"] {
                runs.push(words(&format!(
                    "generate asyncapi {specification}.asyncapi.yaml --lang {language} \
                     --out asyncapi/{specification}/{language}"
                )));
            }
        }
        for (command, out) in [
            (openapi, "openapi"),
            ("generate jsonrpc user-api.openrpc.json", "openrpc"),
            ("generate graphql schema.graphql", "graphql"),
            ("generate protobuf user-service.proto", "protobuf"),
        ] {
            runs.push(words(&format!("{command} --lang {language} --out {out}/{language}")));
        }
    }
    for language in ["python", "typescript", "rust"] {
        runs.push(words(&format!(
            "generate sql queries.sql --schema tables.sql --lang {language} --out sql/{language}"
        )));
    }
    runs.push(words(
        "generate openapi reference_3_1.yaml --lang python --dto msgspec --out openapi/python-msgspec",
    ));
    runs
}

/// The arguments of the generators that only this repository uses.
fn repository_runs() -> Vec<Vec<String>> {
    let mut runs = vec![words("repository-tools php-dto --out php-dto")];
    for specification in ["chat-service", "events-stream"] {
        runs.push(words(&format!(
            "repository-tools asyncapi-fixtures {specification}.asyncapi.yaml --out fixtures/{specification}"
        )));
    }
    runs
}

/// The files that the runs write, by their path with `/` on every platform.
fn generate(work: &Path) -> BTreeMap<String, Vec<u8>> {
    write_inputs(work);
    let inputs = read_tree(work);
    for run in runs() {
        let args: Vec<&str> = run.iter().map(String::as_str).collect();
        let output = run_cli(work, &args);
        assert!(
            output.status.success(),
            "{}: {}",
            run.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    for mut run in repository_runs() {
        run.extend(["--root".to_owned(), work.to_str().expect("UTF-8").to_owned()]);
        repository_tools::run_from(&run).unwrap_or_else(|error| panic!("{}: {error}", run.join(" ")));
    }
    read_tree(work)
        .into_iter()
        .filter(|(path, _)| !inputs.contains_key(path))
        .map(|(path, content)| {
            let parts: Vec<&str> = path.iter().map(|part| part.to_str().expect("UTF-8")).collect();
            (parts.join("/"), content)
        })
        .collect()
}

/// FNV-1a. The hash of the standard library can change with the compiler.
fn hash(content: &[u8]) -> u64 {
    content.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

fn listing(files: &BTreeMap<String, Vec<u8>>) -> String {
    files.iter().fold(String::new(), |mut listing, (path, content)| {
        let lines = content.split(|byte| *byte == b'\n').count() - 1;
        writeln!(listing, "{path} {lines} {:016x}", hash(content)).expect("write to a string");
        listing
    })
}

#[test]
fn two_processes_and_every_platform_generate_the_same_bytes() {
    let (first, second) = (tempdir().expect("temp dir"), tempdir().expect("temp dir"));
    let files = generate(first.path());
    let again = generate(second.path());
    let expected_runs = runs().len() + repository_runs().len();
    assert!(files.len() >= expected_runs, "only {} files were written", files.len());
    assert_eq!(files.keys().collect::<Vec<_>>(), again.keys().collect::<Vec<_>>());
    for (path, content) in &files {
        assert!(*content == again[path], "{path} differs between two processes");
        assert!(!content.contains(&b'\r'), "{path} has a carriage return");
    }

    let snapshot: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/generated_files.txt");
    let listing = listing(&files);
    if std::env::var_os(UPDATE_VARIABLE).is_some() {
        std::fs::create_dir_all(snapshot.parent().expect("a directory")).expect("create the directory");
        std::fs::write(&snapshot, &listing).expect("write the snapshot");
    }
    let expected = text(&snapshot);
    let changed: Vec<&str> = listing
        .lines()
        .filter(|line| !expected.lines().any(|known| known == *line))
        .collect();
    let missing: Vec<&str> = expected
        .lines()
        .filter(|line| !listing.lines().any(|known| known == *line))
        .collect();
    assert!(
        changed.is_empty() && missing.is_empty(),
        "generated but not in the snapshot: {changed:#?}\nin the snapshot but not generated: {missing:#?}"
    );
}
