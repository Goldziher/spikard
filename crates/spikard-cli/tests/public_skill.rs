//! The public skill tells coding agents which commands to run and which tools to call, so every command in it has
//! to run, every option has to exist, and the parameters have to be those of `tools/list`.
//!
//! The tests read the source of the skill. `scripts/sync_public_skills.py --check` compares the copies with it.
//! It needs a POSIX shell for the commands.
#![cfg(all(feature = "mcp", unix))]

#[path = "support/mcp_stdio.rs"]
mod mcp_stdio;

use mcp_stdio::StdioServer;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::tempdir;

const SKILL: &str = "plugin/.ai-rulez/skills/spikard";

/// The schemas that the commands of the skill name, and the file of the repository that stands in for each.
const SCHEMAS: [(&str, &str); 4] = [
    ("api/openapi.yaml", "testing_data/schemas/todo-api.openapi.yaml"),
    ("api/asyncapi.yaml", "testing_data/schemas/chat-service.asyncapi.yaml"),
    ("api/openrpc.json", "testing_data/schemas/user-api.openrpc.json"),
    ("proto/user.proto", "testing_data/schemas/user-service.proto"),
];

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every page of the skill, by its path in the skill.
fn pages() -> BTreeMap<String, String> {
    let root = repository().join(SKILL);
    let mut pages = BTreeMap::new();
    for directory in [root.clone(), root.join("references")] {
        for entry in std::fs::read_dir(&directory).expect("read the skill") {
            let path = entry.expect("directory entry").path();
            if path.extension().is_some_and(|extension| extension == "md") {
                let name = path.strip_prefix(&root).expect("a page of the skill");
                let text = std::fs::read_to_string(&path).expect("read a page");
                pages.insert(name.display().to_string(), text);
            }
        }
    }
    assert!(pages.contains_key("SKILL.md"), "{:?}", pages.keys());
    pages
}

/// The fenced blocks of a page with their language, and the text around them.
fn split_blocks(page: &str) -> (Vec<(String, String)>, String) {
    let mut blocks = Vec::new();
    let mut prose = String::new();
    let mut open: Option<(String, String)> = None;
    for line in page.lines() {
        match (&mut open, line.strip_prefix("```")) {
            (None, Some(language)) => open = Some((language.trim().to_string(), String::new())),
            (None, None) => {
                prose.push_str(line);
                prose.push('\n');
            }
            (Some(_), Some(_)) => blocks.extend(open.take()),
            (Some((_, code)), None) => {
                code.push_str(line);
                code.push('\n');
            }
        }
    }
    assert!(open.is_none(), "a block is not closed");
    (blocks, prose)
}

/// The inline code of a text.
fn code_spans(prose: &str) -> impl Iterator<Item = &str> {
    prose.lines().flat_map(|line| line.split('`').skip(1).step_by(2))
}

fn is_command(line: &str) -> bool {
    line == "spikard" || line.starts_with("spikard ")
}

/// Shell blocks that call the CLI, with the name of their page.
fn command_blocks() -> Vec<(String, String)> {
    let mut found = Vec::new();
    for (page, text) in pages() {
        for (language, code) in split_blocks(&text).0 {
            if code.lines().any(is_command) {
                assert_eq!(language, "bash", "{page}: a command outside of a shell block:\n{code}");
                found.push((page.clone(), code));
            }
        }
    }
    found
}

/// A directory with the schemas that the commands read.
fn write_schemas(workdir: &Path) {
    for (name, source) in SCHEMAS {
        let target = workdir.join(name);
        std::fs::create_dir_all(target.parent().expect("a directory")).expect("create schema directory");
        std::fs::copy(repository().join(source), target).unwrap_or_else(|error| panic!("copy {source}: {error}"));
    }
}

/// Give a server the option `--help`, because it would wait for a client.
fn runnable(code: &str) -> String {
    let mut script = String::new();
    for line in code.lines() {
        script.push_str(line);
        if line == "spikard mcp" || line.starts_with("spikard mcp ") {
            script.push_str(" --help");
        }
        script.push('\n');
    }
    script
}

fn run_shell(workdir: &Path, script: &str) -> Output {
    let binary = Path::new(env!("CARGO_BIN_EXE_spikard"));
    let mut path = vec![binary.parent().expect("a directory").to_path_buf()];
    path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
    Command::new("sh")
        .args(["-e", "-c", script])
        .current_dir(workdir)
        .env("PATH", std::env::join_paths(path).expect("PATH"))
        .env_remove("RUST_LOG")
        .output()
        .expect("sh should start")
}

#[test]
fn every_command_of_the_skill_runs() {
    let mut commands = 0;
    for (page, code) in command_blocks() {
        let workdir = tempdir().expect("temp dir");
        write_schemas(workdir.path());
        let output = run_shell(workdir.path(), &runnable(&code));
        assert!(
            output.status.success(),
            "{page}: {}\n{code}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        commands += code.lines().filter(|line| is_command(line)).count();
    }
    assert!(commands >= 10, "only {commands} commands were run");
}

fn help(command: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_spikard"))
        .args(command)
        .arg("--help")
        .output()
        .expect("spikard should start");
    assert!(output.status.success(), "spikard {command:?} --help failed");
    String::from_utf8(output.stdout).expect("UTF-8 help")
}

/// The commands that the help of `parent` lists.
fn subcommands(parent: &[&str]) -> Vec<String> {
    help(parent)
        .lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| !line.is_empty())
        // A wrapped description continues on a line with a deeper indentation.
        .filter_map(|line| line.strip_prefix("  ").filter(|entry| !entry.starts_with(' ')))
        .filter_map(|entry| entry.split_whitespace().next())
        .filter(|name| *name != "help")
        .map(ToString::to_string)
        .collect()
}

/// The long options in a text.
fn options(text: &str) -> BTreeSet<String> {
    text.split(|character: char| !(character.is_ascii_alphanumeric() || character == '-'))
        .filter(|word| word.starts_with("--") && word.len() > 2)
        .map(ToString::to_string)
        .collect()
}

/// The options of every command, by its words.
fn options_by_command() -> BTreeMap<Vec<String>, BTreeSet<String>> {
    let mut found = BTreeMap::from([(Vec::new(), options(&help(&[])))]);
    let commands = subcommands(&[]);
    assert!(commands.len() > 5, "{commands:?}");
    for command in commands {
        found.insert(vec![command.clone()], options(&help(&[&command])));
        for nested in subcommands(&[&command]) {
            let known = options(&help(&[&command, &nested]));
            found.insert(vec![command.clone(), nested], known);
        }
    }
    found
}

#[test]
fn every_option_of_the_skill_is_in_the_help() {
    let known = options_by_command();
    let mut checked = 0;

    for (page, code) in command_blocks() {
        for line in code.lines().filter(|line| is_command(line)) {
            let words: Vec<String> = line.split_whitespace().skip(1).map(ToString::to_string).collect();
            let command = (0..=words.len().min(2))
                .rev()
                .map(|length| &words[..length])
                .find(|prefix| known.contains_key(*prefix))
                .expect("the command itself is known");
            assert!(!command.is_empty(), "{page}: no such command: {line}");
            for option in options(line) {
                assert!(known[command].contains(&option), "{page}: {line}: no option {option}");
                checked += 1;
            }
        }
    }

    let anywhere: BTreeSet<&String> = known.values().flatten().collect();
    for (page, text) in pages() {
        let prose = split_blocks(&text).1;
        for span in code_spans(&prose) {
            if let Some(words) = span.strip_prefix("spikard ") {
                let command = words.split_whitespace().next().expect("a command").to_string();
                assert!(known.contains_key(&[command][..]), "{page}: no such command: {span}");
            }
            for option in options(span) {
                assert!(anywhere.contains(&option), "{page}: no option {option}");
                checked += 1;
            }
        }
    }
    assert!(checked >= 20, "only {checked} options were compared");
}

/// The parameters of a section of the tool reference, with whether each is required.
fn documented_parameters(section: &str) -> BTreeMap<String, bool> {
    let mut parameters = BTreeMap::new();
    for line in section.lines() {
        let Some(item) = line.strip_prefix("- `") else {
            continue;
        };
        let (names, _) = item.split_once(':').expect("a parameter and its meaning");
        let required = names.contains("(required)");
        for name in format!("`{names}").split('`').skip(1).step_by(2) {
            let previous = parameters.insert(name.to_string(), required);
            assert_eq!(previous, None, "{name} is described twice");
        }
    }
    parameters
}

/// The values of a closed set in a property, or in the definition that it refers to.
fn closed_values<'a>(property: &'a Value, schema: &'a Value) -> Vec<&'a str> {
    if let Some(pointer) = property["$ref"].as_str().and_then(|name| name.strip_prefix('#')) {
        return closed_values(schema.pointer(pointer).expect("the referenced schema"), schema);
    }
    let own = property["enum"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    let nested = property["anyOf"].as_array().into_iter().flatten();
    own.chain(nested.flat_map(|part| closed_values(part, schema)))
        .chain(
            property
                .get("items")
                .into_iter()
                .flat_map(|part| closed_values(part, schema)),
        )
        .collect()
}

#[test]
fn the_tool_reference_has_the_parameters_of_the_server() {
    let page = pages().remove("references/mcp-tools.md").expect("the tool reference");
    let sections: BTreeMap<&str, &str> = page
        .split("\n## `")
        .skip(1)
        .map(|section| section.split_once('`').expect("the name of a tool"))
        .collect();

    let workdir = tempdir().expect("temp dir");
    let mut server = StdioServer::start(workdir.path());
    let tools = server.describe_tools();
    server.finish();

    let names: BTreeSet<&str> = tools.iter().filter_map(|tool| tool["name"].as_str()).collect();
    assert!(!names.is_empty());
    assert_eq!(names, sections.keys().copied().collect::<BTreeSet<_>>());

    let words: BTreeSet<&str> = code_spans(&page).collect();
    for tool in &tools {
        let name = tool["name"].as_str().expect("a name");
        let schema = &tool["inputSchema"];
        let required: BTreeSet<&str> = schema["required"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let properties = schema["properties"].as_object();
        let expected: BTreeMap<String, bool> = properties
            .into_iter()
            .flatten()
            .map(|(parameter, _)| (parameter.clone(), required.contains(parameter.as_str())))
            .collect();
        assert_eq!(documented_parameters(sections[name]), expected, "{name}");

        for (parameter, property) in properties.into_iter().flatten() {
            // The codes are in the reference of the errors.
            for value in closed_values(property, schema).iter().filter(|_| parameter != "code") {
                assert!(words.contains(value), "{name}: {parameter} takes {value:?} too");
            }
        }
    }
}

#[test]
fn the_exit_codes_of_the_skill_name_every_error() {
    let page = pages()
        .remove("references/codegen.md")
        .expect("the reference of the commands");
    let mut documented = BTreeMap::new();
    for line in page.lines() {
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        if let [exit_code, codes] = cells[..]
            && let Ok(exit_code) = exit_code.parse::<u8>()
        {
            documented.extend(code_spans(codes).map(|code| (code.to_string(), exit_code)));
        }
    }
    let actual: BTreeMap<String, u8> = spikard_cli::operations::ErrorCode::ALL
        .iter()
        .map(|code| {
            let exit = spikard_cli::operations::ExitStatus::from(*code).code();
            (code.as_str().to_string(), exit)
        })
        .collect();
    assert_eq!(documented, actual);
}
