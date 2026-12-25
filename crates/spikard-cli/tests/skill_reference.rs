//! Coding agents run the commands of the public skill and call the tools it describes, so every command has to run,
//! every option has to exist, and the parameters have to be those of `tools/list`.
//!
//! The tests read the source of the skill. `scripts/sync_public_skills.py --check` and `ai-rulez verify --plugin` compare
//! the copies with it. The commands need a POSIX shell.
#![cfg(all(feature = "mcp", unix))]

#[path = "support/mcp_stdio.rs"]
mod mcp_stdio;

use mcp_stdio::StdioServer;
use serde_json::Value;
use spikard_cli::operations::{ErrorCode, ExitStatus};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::tempdir;

const SKILL: &str = "plugin/.ai-rulez/skills/spikard";

/// The schemas that the commands of the skill name, and the document in `testing_data/` that stands in for each.
const SCHEMAS: [(&str, &str); 4] = [
    ("api/openapi.yaml", "testing_data/schemas/todo-api.openapi.yaml"),
    ("api/asyncapi.yaml", "testing_data/schemas/chat-service.asyncapi.yaml"),
    ("api/openrpc.json", "testing_data/schemas/user-api.openrpc.json"),
    ("proto/user.proto", "testing_data/schemas/user-service.proto"),
];

/// Fewer than this many commands, options or table entries means that the tests no longer find them.
const MINIMUM_COMMANDS: usize = 10;
const MINIMUM_OPTIONS: usize = 20;
const MINIMUM_OUTPUT_COMMANDS: usize = 5;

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
    assert!(commands >= MINIMUM_COMMANDS, "only {commands} commands were run");
}

#[test]
fn a_failing_command_is_noticed() {
    let workdir = tempdir().expect("temp dir");
    let script = "spikard validate-asyncapi missing.yaml\nspikard features\n";
    assert!(!run_shell(workdir.path(), script).status.success());
}

fn help(command: &[String]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_spikard"))
        .args(command)
        .arg("--help")
        .output()
        .expect("spikard should start");
    assert!(output.status.success(), "spikard {command:?} --help failed");
    String::from_utf8(output.stdout).expect("UTF-8 help")
}

/// The commands that a help text lists.
fn subcommands(help: &str) -> Vec<String> {
    help.lines()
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

/// The options in the help of every command, by the words of the command.
fn options_by_command() -> BTreeMap<Vec<String>, BTreeSet<String>> {
    let mut found = BTreeMap::new();
    let mut pending = vec![Vec::new()];
    while let Some(command) = pending.pop() {
        let text = help(&command);
        pending.extend(subcommands(&text).into_iter().map(|name| {
            let mut nested = command.clone();
            nested.push(name);
            nested
        }));
        found.insert(command, options(&text));
    }
    assert!(found.len() > 10, "{:?}", found.keys());
    found
}

/// Compare a command line, without the leading `spikard`, with the help. Returns the number of its options.
///
/// The command is the longest start of the line that the help knows, for example `generate openapi`. A command that has
/// subcommands takes no other word, so `generate nosuch` is not the command `generate`.
fn check_command(known: &BTreeMap<Vec<String>, BTreeSet<String>>, line: &str) -> Result<usize, String> {
    let words: Vec<String> = line.split_whitespace().map(ToString::to_string).collect();
    let command = (0..=words.len())
        .rev()
        .map(|length| &words[..length])
        .find(|prefix| known.contains_key(*prefix))
        .ok_or("the help of spikard is missing")?;
    let has_subcommands = known
        .keys()
        .any(|other| other.len() > command.len() && other.starts_with(command));
    if has_subcommands && let Some(word) = words[command.len()..].iter().find(|word| !word.starts_with('-')) {
        return Err(format!("no such command: {line}: {word}"));
    }
    let used = options(line);
    match used.iter().find(|option| !known[command].contains(*option)) {
        Some(option) => Err(format!("{line}: no option {option}")),
        None => Ok(used.len()),
    }
}

/// The commands in the first column of the table that says what happens without an output path.
fn commands_without_output(page: &str) -> Vec<&str> {
    page.split("\n## ")
        .find(|section| section.starts_with("Without an output path\n"))
        .into_iter()
        .flat_map(str::lines)
        .filter_map(|line| line.strip_prefix('|')?.split('|').next())
        .flat_map(code_spans)
        .collect()
}

#[test]
fn every_command_and_option_of_the_skill_is_in_the_help() {
    let known = options_by_command();
    let anywhere: BTreeSet<&String> = known.values().flatten().collect();
    let check = |page: &str, line: &str| check_command(&known, line).unwrap_or_else(|error| panic!("{page}: {error}"));
    let mut checked = 0;

    for (page, code) in command_blocks() {
        for line in code.lines().filter_map(|line| line.strip_prefix("spikard ")) {
            checked += check(&page, line);
        }
    }

    for (page, text) in pages() {
        let prose = split_blocks(&text).1;
        for span in code_spans(&prose) {
            if let Some(line) = span.strip_prefix("spikard ") {
                checked += check(&page, line);
                continue;
            }
            for option in options(span) {
                assert!(anywhere.contains(&option), "{page}: no option {option}");
                checked += 1;
            }
        }
    }
    assert!(checked >= MINIMUM_OPTIONS, "only {checked} options were compared");

    let page = pages()
        .remove("references/codegen.md")
        .expect("the reference of the commands");
    let commands = commands_without_output(&page);
    assert!(commands.len() >= MINIMUM_OUTPUT_COMMANDS, "{commands:?}");
    for command in commands {
        check("references/codegen.md", command);
    }
}

#[test]
fn an_unknown_command_or_option_is_noticed() {
    let known = options_by_command();
    for (line, error) in [
        ("nosuch", "no such command: nosuch: nosuch"),
        ("generate nosuch", "no such command: generate nosuch: nosuch"),
        (
            "testing asyncapi nosuch",
            "no such command: testing asyncapi nosuch: nosuch",
        ),
        ("init --dialect", "init --dialect: no option --dialect"),
        (
            "generate openapi --nosuch",
            "generate openapi --nosuch: no option --nosuch",
        ),
    ] {
        assert_eq!(check_command(&known, line), Err(error.to_string()));
    }
    assert_eq!(check_command(&known, "generate openapi api.yaml --lang python"), Ok(1));
    assert_eq!(check_command(&known, "--help"), Ok(1));

    let page = "# Page\n\n## Without an output path\n\n| Command | Result |\n| --- | --- |\n| `generate nosuch`, `init` | \
                Writes `rpc/` |\n\n## Options\n\n| `--lang` | A language |\n";
    assert_eq!(commands_without_output(page), ["generate nosuch", "init"]);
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
    let alternatives = property["anyOf"].as_array().into_iter().flatten();
    own.chain(
        alternatives
            .chain(property.get("items"))
            .flat_map(|part| closed_values(part, schema)),
    )
    .collect()
}

#[test]
fn the_tool_reference_has_the_parameters_of_the_server() {
    let page = pages()
        .remove("references/mcp-tools.md")
        .expect("the reference of the tools");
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
    assert_eq!(sections.keys().copied().collect::<BTreeSet<_>>(), names);

    let words: BTreeSet<&str> = code_spans(&page).collect();
    let mut values = 0;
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
            for value in closed_values(property, schema) {
                assert!(words.contains(value), "{name}: {parameter} takes {value:?} too");
                values += 1;
            }
        }
    }
    assert!(values > names.len(), "only {values} values were compared");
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
    let actual: BTreeMap<String, u8> = ErrorCode::ALL
        .iter()
        .map(|code| (code.as_str().to_string(), ExitStatus::from(*code).code()))
        .collect();
    assert_eq!(documented, actual);
}
