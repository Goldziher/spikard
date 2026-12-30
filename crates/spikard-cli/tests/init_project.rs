//! `spikard init` works in a directory that exists, writes everything or nothing, and gives an agent what it
//! needs to go on.
#![cfg(feature = "mcp")]

#[path = "support/cases.rs"]
mod cases;
#[path = "support/mcp_stdio.rs"]
mod mcp_stdio;

use cases::{document, openapi_routes, read_tree, reset, run_cli};
use mcp_stdio::StdioServer;
use serde_json::{Value, json};
use spikard_cli::operations::Language;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tempfile::{TempDir, tempdir};

fn directory() -> (TempDir, PathBuf) {
    let directory = tempdir().expect("temp dir");
    let path = directory.path().canonicalize().expect("canonical path");
    (directory, path)
}

/// Run `spikard init`, which has to exit with `exit`, and return its document.
fn init(work: &Path, args: &[&str], exit: i32) -> Value {
    let mut all = vec!["init"];
    all.extend(args);
    all.extend(["--format", "json"]);
    let output = run_cli(work, &all);
    assert_eq!(
        output.status.code(),
        Some(exit),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    document(&output)
}

/// Action of every file, by its path relative to `work`.
fn actions(work: &Path, result: &Value) -> BTreeMap<String, String> {
    result["files"]
        .as_array()
        .expect("a list of files")
        .iter()
        .map(|file| {
            let path = Path::new(file["path"].as_str().expect("a path"));
            let relative = path.strip_prefix(work).expect("a path below the root");
            let action = file["action"].as_str().expect("an action");
            (relative.display().to_string(), action.to_string())
        })
        .collect()
}

#[test]
fn an_empty_directory_becomes_a_project() {
    let (_directory, work) = directory();
    std::fs::create_dir(work.join("demo")).expect("create directory");

    let named = init(&work, &["demo"], 0);
    assert_eq!(named["next_steps"][0], "cd demo");
    assert!(work.join("demo/pyproject.toml").is_file());

    let (_directory, here) = directory();
    let result = init(&here, &["demo", "--here"], 0);
    assert!(here.join("pyproject.toml").is_file());
    let steps = result["next_steps"].as_array().expect("a list of steps");
    assert_eq!(steps[0], "uv sync");
    assert_eq!(steps.last().expect("a step"), "spikard generate");
}

#[test]
fn a_cloned_repository_becomes_a_project_and_keeps_its_readme() {
    for language in Language::ALL {
        let (_directory, work) = directory();
        std::fs::create_dir(work.join(".git")).expect("create .git");
        std::fs::write(work.join(".git/HEAD"), "ref: refs/heads/main\n").expect("write HEAD");
        std::fs::write(work.join("README.md"), "# Mine\n").expect("write README");
        let before = read_tree(&work);

        let result = init(&work, &["demo", "--here", "--lang", language.id()], 0);

        let after = read_tree(&work);
        for (path, content) in &before {
            assert_eq!(&after[path], content, "{language}: {}", path.display());
        }
        assert!(after.len() > before.len() + 5, "{language}");
        if let Some(action) = actions(&work, &result).get("README.md") {
            assert_eq!(action, "skip-user-owned");
            assert!(
                result["warnings"][0]
                    .as_str()
                    .is_some_and(|text| text.contains("README.md"))
            );
        }
        for entry in std::fs::read_dir(&work).expect("read directory") {
            let name = entry.expect("directory entry").file_name();
            assert!(!name.to_string_lossy().contains("staging"), "{}", name.display());
        }
    }
}

#[test]
fn conflicts_are_listed_and_nothing_is_written_without_force() {
    let (_directory, work) = directory();
    std::fs::write(work.join("pyproject.toml"), "mine = 1\n").expect("write user file");
    std::fs::write(work.join("AGENTS.md"), "Mine.\n").expect("write user file");
    let before = read_tree(&work);

    let plan = actions(&work, &init(&work, &["demo", "--here", "--dry-run"], 0));
    let conflicts: Vec<&str> = plan
        .iter()
        .filter(|(_, action)| *action == "conflict")
        .map(|(path, _)| path.as_str())
        .collect();
    assert_eq!(conflicts, ["AGENTS.md", "pyproject.toml"]);
    assert_eq!(plan["spikard.toml"], "create");
    assert_eq!(read_tree(&work), before);

    let failure = init(&work, &["demo", "--here"], 5);
    assert_eq!(failure["error"]["code"], "write_conflict");
    let message = failure["error"]["message"].as_str().expect("a message");
    for path in conflicts {
        assert!(message.contains(path), "{message}");
    }
    assert_eq!(read_tree(&work), before);

    let forced = actions(&work, &init(&work, &["demo", "--here", "--force"], 0));
    assert_eq!(forced["pyproject.toml"], "overwrite-forced");
    assert_ne!(read_tree(&work)[Path::new("AGENTS.md")], b"Mine.\n");
}

#[test]
fn here_is_the_working_directory_also_inside_another_project() {
    let (_directory, parent) = directory();
    init(&parent, &["parent", "--here"], 0);
    let before = read_tree(&parent);
    let services = parent.join("services");
    let cases: [(&str, &[&str]); 3] = [("first", &[]), ("second", &["--dir", "."]), ("third", &["--force"])];
    for (name, extra) in cases {
        let work = services.join(name);
        std::fs::create_dir_all(&work).expect("create directory");

        let result = init(&work, &[&[name, "--here"][..], extra].concat(), 0);

        assert!(work.join("spikard.toml").is_file(), "{name}");
        assert_eq!(actions(&work, &result)["spikard.toml"], "create", "{name}");
        assert_eq!(result["next_steps"][0], "uv sync", "{name}");
    }
    let mut after = read_tree(&parent);
    after.retain(|path, _| !path.starts_with("services"));
    assert!(after == before, "the project around the new ones changed");
}

/// The directory cannot take the last files, which is known only once the first ones are there.
#[cfg(target_os = "linux")]
#[test]
fn a_failed_write_leaves_the_directory_unchanged() {
    use std::process::Command;

    let (_directory, work) = directory();
    std::fs::write(work.join("README.md"), "# Mine\n").expect("write README");
    let before = read_tree(&work);

    // ~keep A process may not write files above the limit of 512 bytes, so a longer file fails after shorter
    // ones were written. The signal of the limit is ignored, which turns it into a failed write.
    let output = Command::new("/bin/sh")
        .args(["-c", "trap '' XFSZ; ulimit -f 1; exec \"$0\" \"$@\""])
        .arg(env!("CARGO_BIN_EXE_spikard"))
        .args(["init", "demo", "--here", "--format", "json"])
        .current_dir(&work)
        .output()
        .expect("sh should start");

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(document(&output)["error"]["code"], "internal_error");
    assert_eq!(read_tree(&work), before);
    let entries = std::fs::read_dir(&work).expect("read directory").count();
    assert_eq!(entries, 1, "a directory was left behind");
}

#[test]
fn every_scaffold_tells_an_agent_how_to_go_on() {
    for (language, commands) in [
        (
            Language::Python,
            ["uv sync", "uv run python -m demo.app", "uv run pytest"],
        ),
        (Language::TypeScript, ["pnpm install", "pnpm dev", "pnpm test:run"]),
        (Language::Rust, ["cargo fetch", "cargo run", "cargo test"]),
        (
            Language::Ruby,
            ["bundle install", "bundle exec ruby bin/server", "bundle exec rspec"],
        ),
        (
            Language::Php,
            ["composer install", "php bin/server.php", "composer test"],
        ),
        (Language::Elixir, ["mix deps.get", "mix run run.exs", "mix test"]),
    ] {
        let (_directory, work) = directory();
        init(&work, &["demo", "--lang", language.id()], 0);
        let project = work.join("demo");
        assert!(project.join("spikard.toml").is_file(), "{language}");
        let agents = std::fs::read_to_string(project.join("AGENTS.md")).expect("read AGENTS.md");
        for command in commands
            .into_iter()
            .chain(["spikard generate", "spikard validate openapi api/openapi.yaml"])
        {
            assert!(agents.contains(&format!("`{command}`")), "{language}: {command}");
        }
        for (path, content) in read_tree(&project) {
            let text = String::from_utf8_lossy(&content).into_owned();
            for placeholder in ["example.com", "Your Name", "yourusername", "your-vendor"] {
                assert!(!text.contains(placeholder), "{language}: {}", path.display());
            }
        }

        let mut server = StdioServer::start_from_config(&project);
        assert!(server.list_tools().contains("generate_project"), "{language}");
        let result = server.call_tool("generate_project", &json!({}));
        assert!(
            actions(&project, &result).contains_key(&format!("generated/{}", openapi_routes(language.id()))),
            "{language}: {result}"
        );
        server.finish();
    }
}

#[test]
fn the_routes_of_a_schema_are_in_the_scaffold() {
    for language in Language::ALL {
        let (_directory, base) = directory();
        let work = base.join("work");
        reset(&work);
        init(&work, &["demo", "--lang", language.id(), "--from", "openapi.yaml"], 0);

        let project = work.join("demo");
        let routes = project.join("generated").join(openapi_routes(language.id()));
        let code = std::fs::read_to_string(&routes).expect("read the generated code");
        assert!(code.contains("/notes"), "{language}:\n{code}");
        assert_eq!(
            std::fs::read(project.join("api/openapi.yaml")).expect("read the copy"),
            std::fs::read(work.join("openapi.yaml")).expect("read the schema")
        );

        // The project file describes the run, so another one changes nothing.
        let before = read_tree(&project);
        let output = run_cli(&project, &["generate"]);
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let after = read_tree(&project);
        assert!(
            before.keys().eq(after.keys()),
            "{language}: another run changes the files"
        );
        for (path, content) in &before {
            assert_eq!(
                String::from_utf8_lossy(content),
                String::from_utf8_lossy(&after[path]),
                "{language}: another run changes {}",
                path.display()
            );
        }
    }
}

#[test]
fn every_kind_of_schema_starts_a_project() {
    for (schema, table) in [
        ("asyncapi.yaml", "[[generate.asyncapi]]"),
        ("openrpc.json", "[[generate.jsonrpc]]"),
        ("schema.graphql", "[[generate.graphql]]"),
        ("proto/messages.proto", "[[generate.protobuf]]"),
    ] {
        let (_directory, base) = directory();
        let work = base.join("work");
        reset(&work);
        let result = init(&work, &["demo", "--from", schema], 0);
        let text = std::fs::read_to_string(work.join("demo/spikard.toml")).expect("read project file");
        assert!(text.contains(table), "{schema}:\n{text}");
        let generated = actions(&work, &result)
            .into_keys()
            .filter(|path| path.starts_with("demo/generated/"))
            .count();
        assert!(generated > 0, "{schema}: {result}");
        let steps = result["next_steps"].as_array().expect("a list of steps");
        assert!(!steps.contains(&json!("spikard generate")), "{schema}: {steps:?}");
    }
}

#[test]
fn a_schema_in_the_project_directory_is_not_copied() {
    let (_directory, base) = directory();
    let work = base.join("work");
    reset(&work);
    std::fs::remove_file(work.join("spikard.toml")).expect("remove project file");

    init(&work, &["demo", "--here", "--from", "openapi.yaml"], 0);

    assert!(!work.join("api").exists());
    let text = std::fs::read_to_string(work.join("spikard.toml")).expect("read project file");
    assert!(text.contains("schema = \"openapi.yaml\""), "{text}");
    assert!(work.join("generated/routes.py").is_file());
}

#[test]
fn a_schema_that_cannot_start_a_project_is_refused_before_the_first_write() {
    let (_directory, base) = directory();
    let work = base.join("work");
    reset(&work);
    std::fs::write(work.join("broken.json"), "{ \"openapi\": \"3.1.0\", \"info\": 1 }").expect("write schema");
    let before = read_tree(&work);
    for (schema, code) in [
        ("missing.yaml", "input_not_found"),
        ("broken.json", "invalid_input"),
        ("spikard.toml", "invalid_input"),
        ("queries.sql", "invalid_input"),
        // Its import would be missing next to the copy.
        ("echo.proto", "invalid_input"),
    ] {
        let failure = init(&work, &["demo", "--from", schema], 3);
        assert_eq!(failure["error"]["code"], code, "{schema}: {failure}");
        assert_eq!(read_tree(&work), before, "{schema}");
    }
}
