//! The schemas in `tools/list` describe every parameter and every result, and are part of the interface.
#![cfg(feature = "mcp")]

#[path = "support/cases.rs"]
mod cases;
#[path = "support/mcp_stdio.rs"]
mod mcp_stdio;

use cases::{Case, generation_cases, report_cases, reset};
use mcp_stdio::StdioServer;
use serde_json::{Map, Value, json};
use spikard_cli::operations::{ErrorCode, ExitStatus, OPERATIONS};
use std::collections::BTreeSet;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use tempfile::tempdir;

/// Set this variable to write the snapshot and the documentation instead of comparing them.
const UPDATE_SCHEMAS: &str = "SPIKARD_UPDATE_SCHEMAS";

/// Parameters with a closed set of values.
const CLOSED_SETS: [&str; 8] = [
    "code",
    "language",
    "languages",
    "dto",
    "target",
    "dialect",
    "decimal_mode",
    "kind",
];

/// Strings that are neither a path nor one of a closed set.
const FREE_TEXT: [(&str, &str); 3] = [
    ("init_project", "name"),
    ("generate_sql", "api_title"),
    ("generate_sql", "api_version"),
];

fn tools() -> Vec<Value> {
    let workdir = tempdir().expect("temp dir");
    let mut server = StdioServer::start(workdir.path());
    let tools = server.describe_tools();
    server.finish();
    assert_eq!(tools.len(), OPERATIONS.len());
    tools
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn properties(schema: &Value) -> impl Iterator<Item = (&String, &Value)> {
    schema["properties"].as_object().into_iter().flatten()
}

/// Kind of a parameter.
#[derive(Debug, PartialEq, Eq)]
enum Kind {
    Path,
    OneOf(Vec<String>),
    Plain(String),
    List(Box<Self>),
}

impl Kind {
    /// Kind of `schema`, a part of the document `root`.
    fn of(schema: &Value, root: &Value) -> Self {
        if let Some(reference) = schema["$ref"].as_str() {
            if reference.ends_with("/ProjectPath") {
                return Self::Path;
            }
            let pointer = reference.strip_prefix('#').expect("a local reference");
            return Self::of(root.pointer(pointer).expect("the referenced schema"), root);
        }
        if let Some(alternatives) = schema["anyOf"].as_array() {
            let present: Vec<&Value> = alternatives
                .iter()
                .filter(|alternative| alternative["type"] != "null")
                .collect();
            assert_eq!(present.len(), 1, "more than one type: {schema}");
            return Self::of(present[0], root);
        }
        if let Some(values) = schema["enum"].as_array() {
            let values = values.iter().filter_map(Value::as_str).map(ToString::to_string);
            return Self::OneOf(values.collect());
        }
        if schema["type"] == "array" {
            return Self::List(Box::new(Self::of(&schema["items"], root)));
        }
        Self::Plain(
            schema["type"]
                .as_str()
                .unwrap_or_else(|| panic!("no type: {schema}"))
                .to_string(),
        )
    }

    fn element(&self) -> &Self {
        match self {
            Self::List(element) => element.element(),
            _ => self,
        }
    }

    fn describe(&self) -> String {
        match self {
            Self::Path => "path".to_string(),
            Self::OneOf(values) => format!("`{}`", values.join("`, `")),
            Self::Plain(name) => name.clone(),
            Self::List(element) => format!("list of {}", element.describe()),
        }
    }
}

#[test]
fn every_parameter_is_described_and_every_closed_set_is_listed() {
    let mut closed_sets = 0;
    let mut free_text = BTreeSet::new();
    for tool in tools() {
        let name = text(&tool, "name");
        assert!(!text(&tool, "description").is_empty(), "{name}");
        let schema = &tool["inputSchema"];
        assert_eq!(schema["type"], "object", "{name}");
        for (parameter, property) in properties(schema) {
            assert!(
                !text(property, "description").is_empty(),
                "{name} {parameter} has no description"
            );
            let kind = Kind::of(property, schema);
            match kind.element() {
                Kind::OneOf(values) => {
                    assert!(values.len() > 1, "{name} {parameter}: {values:?}");
                    assert!(
                        CLOSED_SETS.contains(&parameter.as_str()),
                        "add {parameter} to CLOSED_SETS"
                    );
                    closed_sets += 1;
                }
                other => {
                    assert!(
                        !CLOSED_SETS.contains(&parameter.as_str()),
                        "{name} {parameter} does not list its values"
                    );
                    if *other == Kind::Plain("string".to_string()) {
                        free_text.insert((name.to_string(), parameter.clone()));
                    }
                }
            }
        }
    }
    assert!(closed_sets > CLOSED_SETS.len(), "only {closed_sets} closed sets");
    let expected = FREE_TEXT.map(|(tool, parameter)| (tool.to_string(), parameter.to_string()));
    assert_eq!(free_text, BTreeSet::from(expected));
}

/// Check the description of every property below `schema` and return their number.
fn check_descriptions(context: &str, schema: &Value) -> usize {
    match schema {
        Value::Object(object) => {
            let mut count = 0;
            if let Some(Value::Object(fields)) = object.get("properties") {
                for (field, property) in fields {
                    // The tag of a variant has one value, and the variant is described.
                    let described = !text(property, "description").is_empty() || property.get("const").is_some();
                    assert!(described, "{context}: {field} has no description");
                    count += 1;
                }
            }
            count
                + object
                    .values()
                    .map(|value| check_descriptions(context, value))
                    .sum::<usize>()
        }
        Value::Array(values) => values.iter().map(|value| check_descriptions(context, value)).sum(),
        _ => 0,
    }
}

#[test]
fn every_output_schema_is_a_described_object() {
    for tool in tools() {
        let name = text(&tool, "name");
        let schema = &tool["outputSchema"];
        assert_eq!(schema["type"], "object", "{name}");
        assert!(check_descriptions(name, schema) > 0, "{name} has no output fields");
    }
}

fn assert_valid(tool: &Value, document: &Value) {
    let validator = jsonschema::validator_for(&tool["outputSchema"]).expect("the output schema is valid");
    let errors: Vec<String> = validator.iter_errors(document).map(|error| error.to_string()).collect();
    assert!(errors.is_empty(), "{}: {errors:?}\n{document}", text(tool, "name"));
    assert!(
        !validator.is_valid(&json!({})),
        "{} accepts anything",
        text(tool, "name")
    );
}

#[test]
fn every_result_matches_the_output_schema_of_its_tool() {
    let directory = tempdir().expect("temp dir");
    let work = directory.path().join("work");
    let mut cases: Vec<Case> = generation_cases();
    cases.extend(report_cases());
    let mut checked = BTreeSet::new();
    for case in cases {
        reset(&work);
        let mut server = StdioServer::start(&work);
        let tools = server.describe_tools();
        let tool = tools
            .iter()
            .find(|tool| text(tool, "name") == case.tool)
            .expect("the tool is listed");
        let document = server.call_tool(case.tool, &case.arguments);
        assert_valid(tool, &document);
        if case.command.starts_with("generate") {
            assert!(document["files"].is_array(), "{}: {document}", case.tool);
            assert!(document["warnings"].is_array(), "{}: {document}", case.tool);
        }

        // Clients validate the content of a failed call as well.
        if tool["inputSchema"]["properties"].get("schema").is_some() {
            let mut arguments = case.arguments.clone();
            let missing = json!("missing.txt");
            let is_list = arguments["schema"].is_array();
            arguments["schema"] = if is_list { json!([missing]) } else { missing };
            let error = server.call_tool_error(case.tool, &arguments);
            assert_eq!(error["code"], "input_not_found", "{}", case.tool);
            assert_valid(tool, &json!({ "error": error }));
        }
        server.finish();
        checked.insert(case.tool);
    }
    assert_eq!(checked.len(), OPERATIONS.len());
}

fn is_update() -> bool {
    std::env::var_os(UPDATE_SCHEMAS).is_some()
}

fn crate_path(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

#[test]
fn the_tool_schemas_are_those_of_the_snapshot() {
    let mut current = Map::new();
    for tool in tools() {
        current.insert(
            text(&tool, "name").to_string(),
            json!({ "inputSchema": tool["inputSchema"], "outputSchema": tool["outputSchema"] }),
        );
    }
    let current = Value::Object(current);
    let path = crate_path("tests/snapshots/mcp_tools.json");
    if is_update() {
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("create snapshot directory");
        let text = serde_json::to_string_pretty(&current).expect("a schema is JSON");
        std::fs::write(&path, format!("{text}\n")).expect("write snapshot");
    }
    let snapshot = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} ({error}): run this test with {UPDATE_SCHEMAS}=1", path.display()));
    let snapshot: Value = serde_json::from_str(&snapshot).expect("the snapshot is JSON");
    for (name, schemas) in current.as_object().expect("an object") {
        assert_eq!(
            schemas, &snapshot[name],
            "{name} changed. If this is meant, run this test with {UPDATE_SCHEMAS}=1"
        );
    }
    assert_eq!(current, snapshot, "a tool was removed");
}

/// Documents that say how many tools the server has.
const TOOL_COUNTS: [&str; 4] = [
    "README.md",
    "templates/readme/root.md",
    "docs/mcp.md",
    "docs/guides/agent-plugins.md",
];

const NUMBERS: [&str; 21] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
];

/// The numbers in front of the word "tools", as digits or as a word.
fn stated_tool_counts(page: &str) -> Vec<usize> {
    let words: Vec<String> = page
        .split_whitespace()
        .map(|word| {
            word.trim_matches(|character: char| !character.is_alphanumeric())
                .to_lowercase()
        })
        .collect();
    words
        .windows(2)
        .filter(|pair| pair[1] == "tools")
        .filter_map(|pair| {
            let word = pair[0].as_str();
            word.parse()
                .ok()
                .or_else(|| NUMBERS.iter().position(|number| *number == word))
        })
        .collect()
}

#[test]
fn the_documents_state_the_number_of_tools() {
    let count = tools().len();
    for document in TOOL_COUNTS {
        let page = std::fs::read_to_string(crate_path("../..").join(document)).expect(document);
        assert_eq!(stated_tool_counts(&page), [count], "{document}");
    }
}

#[test]
fn a_tool_count_is_found_as_a_word_and_as_a_number() {
    assert_eq!(
        stated_tool_counts("**Thirteen** tools are exposed, and 2 tools. The tools stay."),
        [13, 2]
    );
}

/// The Hermes plugin accepts only the tools that it lists, so its list has to follow the server.
#[test]
fn the_hermes_bridge_knows_every_tool() {
    let path = crate_path("../../plugin/.ai-rulez/hermes/index.py");
    let bridge = std::fs::read_to_string(path).expect("read the bridge");
    let (_, list) = bridge.split_once("TOOL_NAMES = [").expect("the bridge lists its tools");
    let (list, _) = list.split_once(']').expect("the list ends");
    let listed: BTreeSet<&str> = list.split('"').skip(1).step_by(2).collect();
    let tools = tools();
    let served: BTreeSet<&str> = tools.iter().map(|tool| text(tool, "name")).collect();
    assert_eq!(listed, served);
}

/// Text for a cell of a Markdown table.
fn cell(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('|', "\\|")
}

fn tool_reference() -> String {
    let mut out = String::new();
    for tool in tools() {
        let schema = &tool["inputSchema"];
        let access = if tool["annotations"]["readOnlyHint"] == json!(true) {
            "Read-only."
        } else {
            "Not read-only."
        };
        writeln!(
            out,
            "#### `{}`\n\n{} {access}\n",
            text(&tool, "name"),
            text(&tool, "description")
        )
        .expect("write to a string");
        if properties(schema).next().is_none() {
            out.push_str("No parameters.\n\n");
            continue;
        }
        out.push_str("| Parameter | Type or values | Default | Description |\n|---|---|---|---|\n");
        let required = schema["required"].as_array().cloned().unwrap_or_default();
        for (parameter, property) in properties(schema) {
            let default = match property.get("default") {
                _ if required.contains(&json!(parameter)) => "required".to_string(),
                None | Some(Value::Null) => String::new(),
                Some(default) => format!("`{default}`"),
            };
            writeln!(
                out,
                "| `{parameter}` | {} | {default} | {} |",
                Kind::of(property, schema).describe(),
                cell(text(property, "description"))
            )
            .expect("write to a string");
        }
        out.push('\n');
    }
    out.trim_end().to_string()
}

fn error_reference() -> String {
    let mut out = String::from("| Code | CLI exit code | Meaning |\n|---|---|---|\n");
    for code in ErrorCode::ALL {
        writeln!(
            out,
            "| `{}` | {} | {} |",
            code.as_str(),
            ExitStatus::from(code).code(),
            cell(code.meaning())
        )
        .expect("write to a string");
    }
    out.trim_end().to_string()
}

/// Replace the generated part `name` of `page`, or append it under `heading` if the page has none.
fn with_generated(page: &str, name: &str, heading: &str, content: &str) -> String {
    let begin = format!("<!-- begin generated: {name} -->");
    let end = format!("<!-- end generated: {name} -->");
    let block = format!("{begin}\n\n{content}\n\n{end}");
    match (page.find(&begin), page.find(&end)) {
        (Some(start), Some(stop)) if start < stop => {
            format!("{}{block}{}", &page[..start], &page[stop + end.len()..])
        }
        _ => format!("{}\n\n### {heading}\n\n{block}\n", page.trim_end()),
    }
}

/// The words of a page. A formatter may align the tables, which changes spaces and the rules below headers.
fn words(page: &str) -> Vec<&str> {
    page.split(|character: char| character.is_whitespace() || character == '|')
        .filter(|word| !word.is_empty() && !word.chars().all(|character| matches!(character, '-' | ':')))
        .collect()
}

#[test]
fn the_documentation_is_that_of_the_schemas() {
    let path = crate_path("../../docs/mcp.md");
    let page = std::fs::read_to_string(&path).expect("read docs/mcp.md");
    let current = with_generated(&page, "mcp-tools", "Tool reference", &tool_reference());
    let current = with_generated(&current, "mcp-errors", "Error codes", &error_reference());
    if is_update() {
        std::fs::write(&path, &current).expect("write docs/mcp.md");
        return;
    }
    assert!(
        words(&page) == words(&current),
        "the generated parts of docs/mcp.md are out of date: run this test with {UPDATE_SCHEMAS}=1"
    );
}

#[test]
fn a_generated_part_is_replaced_in_place() {
    let first = with_generated("# Page\n", "part", "Part", "one");
    assert!(first.contains("### Part") && first.contains("one"));
    let second = with_generated(&format!("{first}\nAfter\n"), "part", "Part", "two");
    assert!(second.contains("two") && !second.contains("one"));
    assert_eq!(second.matches("### Part").count(), 1);
    assert!(second.ends_with("\nAfter\n"));
}
