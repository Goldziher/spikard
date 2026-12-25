//! Finds the place in a schema that an error of a generator is about.
//!
//! Some parsers report a position, and some errors only quote the construct. The location of a diagnostic is
//! the closest place that can be told from either, at worst the start of the document.

use super::error::{line_and_column, position};
use super::options::SpecInput;
use super::spec;
use crate::codegen::{CodegenRequest, CodegenTargetKind, SchemaKind};
use crate::workspace::Workspace;
use asyncapiv3::spec::channel::Channels;
use asyncapiv3::spec::component::Components;
use asyncapiv3::spec::info::Info;
use asyncapiv3::spec::operation::Operations;
use asyncapiv3::spec::server::Servers;
use scythe_core::analyzer::analyze;
use scythe_core::catalog::Catalog;
use scythe_core::dialect::SqlDialect;
use scythe_core::parser::parse_query_with_dialect;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use spikard_codegen::CodegenError;
use spikard_codegen::frontend::openapi;
use spikard_codegen::sql::{AnnotationParseError, BuildOptions, RouteBuildError, route_from_query};
use std::path::{Path, PathBuf};

/// Place in a schema: a line and a column, or a JSON Pointer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct SpecLocation {
    /// File with the finding, which can be an import or a DDL file
    pub path: PathBuf,
    /// Line in the file, starting at 1; absent if there is a pointer
    pub line: Option<u64>,
    /// Column in the line, starting at 1; absent if there is a pointer
    pub column: Option<u64>,
    /// JSON Pointer to the value, empty for the whole document; absent if there is a line
    pub pointer: Option<String>,
}

impl SpecLocation {
    /// A file without a place in it, for a file that cannot be read.
    pub(super) fn of_file(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            line: None,
            column: None,
            pointer: None,
        }
    }

    pub(super) fn at_pointer(path: &Path, pointer: String) -> Self {
        Self {
            path: path.to_path_buf(),
            line: None,
            column: None,
            pointer: Some(pointer),
        }
    }

    fn at_line(path: &Path, (line, column): (u64, u64)) -> Self {
        Self {
            path: path.to_path_buf(),
            line: Some(line),
            column: Some(column),
            pointer: None,
        }
    }
}

const START: (u64, u64) = (1, 1);

/// Find the place that `error` is about, which a generator returned for `request`.
pub(super) fn locate(workspace: &Workspace, request: &CodegenRequest, error: &anyhow::Error) -> SpecLocation {
    let path = &request.schema_path;
    if let CodegenTargetKind::SqlHandlers {
        schema_paths, dialect, ..
    } = &request.target
    {
        return in_sql(workspace, path, schema_paths, *dialect);
    }
    let kind = match request.schema_kind {
        SchemaKind::OpenApi => SpecInput::Openapi,
        SchemaKind::AsyncApi => SpecInput::Asyncapi,
        SchemaKind::OpenRpc => SpecInput::Openrpc,
        SchemaKind::GraphQL => SpecInput::Graphql,
        SchemaKind::Protobuf => SpecInput::Protobuf,
        SchemaKind::Sql => SpecInput::Sql,
    };
    std::fs::read_to_string(path).map_or_else(
        |_| SpecLocation::of_file(path),
        |text| in_document(kind, path, &text, error),
    )
}

/// Find the place that `error` is about in the schema `text` at `path`, which is one file.
pub(super) fn in_document(kind: SpecInput, path: &Path, text: &str, error: &anyhow::Error) -> SpecLocation {
    if kind == SpecInput::Protobuf {
        return in_proto(path, text, error);
    }
    if let Some(position) = position(error) {
        return SpecLocation::at_line(path, position);
    }
    if kind == SpecInput::Graphql && !text.trim_start().starts_with('{') {
        return SpecLocation::at_line(path, duplicate_definition(text, error).unwrap_or(START));
    }
    let Some(document) = spec::document(text) else {
        return SpecLocation::at_line(path, START);
    };
    let pointer = match kind {
        SpecInput::Asyncapi => in_asyncapi(&document, error),
        SpecInput::Openapi => match openapi::parse(text) {
            Err(CodegenError::InvalidSpec { pointer, .. }) => pointer,
            Err(CodegenError::UnsupportedSpecVersion(_)) => "/openapi".to_string(),
            _ => String::new(),
        },
        SpecInput::Openrpc if mentions(error, "Unsupported OpenRPC version") => "/openrpc".to_string(),
        SpecInput::Graphql => ["/__schema", "/data/__schema"]
            .into_iter()
            .find(|pointer| document.pointer(pointer).is_some())
            .unwrap_or_default()
            .to_string(),
        _ => String::new(),
    };
    // A field that is missing altogether is a finding about the document.
    let pointer = if document.pointer(&pointer).is_some() {
        pointer
    } else {
        String::new()
    };
    SpecLocation::at_pointer(path, pointer)
}

fn mentions(error: &anyhow::Error, text: &str) -> bool {
    error.chain().any(|cause| cause.to_string().contains(text))
}

/// The type of an `AsyncAPI` document has a variant per version, and errors in such a type have no position.
fn in_asyncapi(document: &Value, error: &anyhow::Error) -> String {
    if document["asyncapi"] != "3.0.0" {
        return "/asyncapi".to_string();
    }
    if mentions(error, "does not define any channels") {
        return "/channels".to_string();
    }
    if mentions(error, "is not supported for") || mentions(error, "Unsupported protocol") {
        return "/servers".to_string();
    }
    if serde_json::from_value::<Info>(document["info"].clone()).is_err() {
        return "/info".to_string();
    }
    wrong_entry::<Servers>("/servers", &document["servers"], |entry| entry)
        .or_else(|| wrong_entry::<Channels>("/channels", &document["channels"], |entry| entry))
        .or_else(|| wrong_entry::<Operations>("/operations", &document["operations"], |entry| entry))
        .or_else(|| {
            document["components"]
                .as_object()?
                .iter()
                .find_map(|(section, entries)| {
                    let pointer = format!("/components/{}", escaped(section));
                    wrong_entry::<Components>(&pointer, entries, |entry| {
                        Value::Object(Map::from_iter([(section.clone(), entry)]))
                    })
                })
        })
        .unwrap_or_default()
}

/// Pointer to the first entry of the map `entries` that does not parse as `T` once it is alone in the map.
fn wrong_entry<T: DeserializeOwned>(pointer: &str, entries: &Value, wrap: impl Fn(Value) -> Value) -> Option<String> {
    if entries.is_null() {
        return None;
    }
    let Some(entries) = entries.as_object() else {
        return Some(pointer.to_string());
    };
    entries
        .iter()
        .find(|(name, entry)| {
            let alone = Value::Object(Map::from_iter([((*name).clone(), (*entry).clone())]));
            serde_json::from_value::<T>(wrap(alone)).is_err()
        })
        .map(|(name, _)| format!("{pointer}/{}", escaped(name)))
}

fn escaped(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

/// Position of the second definition of a GraphQL type that the message says is defined twice.
fn duplicate_definition(sdl: &str, error: &anyhow::Error) -> Option<(u64, u64)> {
    let message = error.root_cause().to_string();
    let (_, name) = message.split_once("Duplicate type definition: '")?;
    let (name, _) = name.split_once('\'')?;
    let is_definition = |line: &str| {
        let mut words = line.split(|character: char| !(character.is_alphanumeric() || character == '_'));
        let keyword = words.next().unwrap_or_default();
        ["type", "interface", "union", "enum", "input", "scalar"].contains(&keyword)
            && words.find(|word| !word.is_empty()) == Some(name)
    };
    let (index, line) = sdl
        .lines()
        .enumerate()
        .filter(|(_, line)| is_definition(line.trim_start()))
        .nth(1)?;
    Some((number(index + 1), indentation(line) + 1))
}

/// The proto parser quotes the line that it does not understand, and names the file in the causes.
fn in_proto(path: &Path, text: &str, error: &anyhow::Error) -> SpecLocation {
    let messages: Vec<String> = error.chain().map(ToString::to_string).collect();
    let refused = messages
        .iter()
        .find_map(|message| message.strip_prefix("Refused the import \"")?.split_once("\" of "));
    let file = refused
        .map(|(_, file)| file)
        .or_else(|| {
            messages
                .iter()
                .rev()
                .find_map(|message| message.strip_prefix("Failed to parse proto schema from "))
        })
        .map_or_else(|| path.to_path_buf(), PathBuf::from);
    let text = if file == path {
        text.to_string()
    } else {
        std::fs::read_to_string(&file).unwrap_or_default()
    };
    let quoted = refused
        .map(|(import, _)| import)
        .or_else(|| messages.iter().find_map(|message| quoted_proto(message)));
    let position = quoted.and_then(|quoted| {
        text.lines()
            .enumerate()
            .find(|(_, line)| line.contains(quoted))
            .map(|(index, line)| (number(index + 1), indentation(line) + 1))
    });
    SpecLocation::at_line(&file, position.unwrap_or(START))
}

/// Part of a .proto file that a message of its parser quotes.
fn quoted_proto(message: &str) -> Option<&str> {
    if message.starts_with("Only proto3 syntax is supported") {
        return Some("syntax");
    }
    ["in line: ", "declaration: ", "resolving imports: "]
        .iter()
        .find_map(|marker| message.split_once(marker))
        .map(|(_, quoted)| quoted.trim())
}

/// The errors about SQL name neither the query nor the line, so run each step again on one file and one query
/// at a time.
fn in_sql(workspace: &Workspace, queries: &Path, schemas: &[PathBuf], dialect: SqlDialect) -> SpecLocation {
    let mut tables: Vec<(PathBuf, String)> = Vec::new();
    for path in schemas {
        for file in sql_files(workspace, path) {
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            tables.push((file, text));
        }
    }
    let ddl: Vec<&str> = tables.iter().map(|(_, text)| text.as_str()).collect();
    let Ok(catalog) = Catalog::from_ddl_with_dialect(&ddl, &dialect) else {
        return in_ddl(&tables, &ddl, dialect).unwrap_or_else(|| SpecLocation::at_line(queries, START));
    };
    for file in sql_files(workspace, queries) {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        for (first_line, query) in queries_of(&text) {
            if let Some(line) = wrong_line(query, dialect, &catalog) {
                return SpecLocation::at_line(&file, (first_line + line - 1, 1));
            }
        }
    }
    SpecLocation::at_line(queries, START)
}

/// Place of the first error in the DDL. Adding one file at a time tells which one has it.
fn in_ddl(tables: &[(PathBuf, String)], ddl: &[&str], dialect: SqlDialect) -> Option<SpecLocation> {
    tables.iter().enumerate().find_map(|(index, (file, text))| {
        let error = Catalog::from_ddl_with_dialect(&ddl[..=index], &dialect).err()?;
        let position = sql_position(&error.to_string(), text).unwrap_or(START);
        Some(SpecLocation::at_line(file, position))
    })
}

/// Line in `query` that is wrong, if any is.
fn wrong_line(query: &str, dialect: SqlDialect, catalog: &Catalog) -> Option<u64> {
    let Ok(parsed) = parse_query_with_dialect(query, &dialect) else {
        return Some(1);
    };
    let Ok(analyzed) = analyze(catalog, &parsed) else {
        return Some(1);
    };
    match route_from_query(&analyzed, catalog, &BuildOptions::default()) {
        Ok(_) => None,
        Err(RouteBuildError::Annotation(error)) => Some(annotation_line(&error).unwrap_or(1)),
        Err(RouteBuildError::NeutralType(_)) => Some(1),
    }
}

fn annotation_line(error: &AnnotationParseError) -> Option<u64> {
    match error {
        AnnotationParseError::MalformedHttp { line, .. }
        | AnnotationParseError::UnknownMethod { line, .. }
        | AnnotationParseError::DuplicateHttp { line }
        | AnnotationParseError::MalformedHttpParam { line, .. }
        | AnnotationParseError::UnknownBinding { line, .. }
        | AnnotationParseError::MalformedHttpStatus { line, .. }
        | AnnotationParseError::MalformedHttpAuth { line, .. }
        | AnnotationParseError::UnknownApiKeyLocation { line, .. } => (*line > 0).then(|| number(*line)),
        AnnotationParseError::IncompatibleCommand { .. } | AnnotationParseError::MethodCommandMismatch { .. } => None,
    }
}

/// Position in a message of the SQL parser, such as `found: ( at Line: 2, Column: 14`.
///
/// The catalog drops some statements before it parses the rest, which moves the lines after them. The position
/// counts only if the token that the message quotes is there in `text`.
fn sql_position(message: &str, text: &str) -> Option<(u64, u64)> {
    let (_, found) = message.split_once("found: ")?;
    let (token, position) = found.split_once(" at Line: ")?;
    let (line, column) = position.split_once(", Column: ")?;
    let column: String = column.chars().take_while(char::is_ascii_digit).collect();
    let (line, column) = line_and_column(line, &column)?;
    let before = |position: u64| usize::try_from(position.checked_sub(1)?).ok();
    let rest: String = text.lines().nth(before(line)?)?.chars().skip(before(column)?).collect();
    (!token.is_empty() && rest.starts_with(token)).then_some((line, column))
}

/// The `.sql` files that a path stands for: itself, or those of a directory that do not leave the project.
fn sql_files(workspace: &Workspace, path: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(path) else {
        return vec![path.to_path_buf()];
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            let extension = path.extension().unwrap_or_default();
            path.is_file() && extension.eq_ignore_ascii_case("sql")
        })
        .filter_map(|path| workspace.confine(&path).ok())
        .collect();
    files.sort();
    files
}

/// Every query with the number of its first line. A query starts at its `@name` annotation.
fn queries_of(text: &str) -> Vec<(u64, &str)> {
    let mut starts = Vec::new();
    let mut offset = 0;
    for (index, line) in text.split_inclusive('\n').enumerate() {
        let start = line.trim_start().to_ascii_lowercase();
        if start.starts_with("-- @name") || start.starts_with("--@name") {
            starts.push((number(index + 1), offset));
        }
        offset += line.len();
    }
    starts
        .iter()
        .enumerate()
        .map(|(index, (line, start))| {
            let end = starts.get(index + 1).map_or(text.len(), |(_, end)| *end);
            (*line, &text[*start..end])
        })
        .collect()
}

fn indentation(line: &str) -> u64 {
    number(line.chars().take_while(|character| character.is_whitespace()).count())
}

fn number(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::anyhow;

    #[test]
    fn the_second_definition_of_a_type_is_the_wrong_one() {
        let sdl = "type Query {\n  user: User\n}\ntype User {\n  id: ID\n}\n  enum User {\n  A\n}\n";
        let error = anyhow!("Duplicate type definition: 'User' is defined more than once in the schema");
        assert_eq!(duplicate_definition(sdl, &error), Some((7, 3)));
    }

    #[test]
    fn a_refused_import_is_located_at_its_line() {
        let text = "syntax = \"proto3\";\n\nimport \"../a.proto\";\n";
        let error = anyhow!("outside").context("Refused the import \"../a.proto\" of api.proto");
        let path = Path::new("api.proto");
        assert_eq!(in_proto(path, text, &error), SpecLocation::at_line(path, (3, 1)));
    }

    #[test]
    fn queries_keep_their_line_numbers() {
        let text = "-- comment\n-- @name One\nSELECT 1;\n\n-- @name Two\nSELECT 2;\n";
        assert_eq!(
            queries_of(text),
            [(2, "-- @name One\nSELECT 1;\n\n"), (5, "-- @name Two\nSELECT 2;\n"),]
        );
    }

    #[test]
    fn a_position_is_read_from_the_message_of_the_sql_parser() {
        let message = "Expected: identifier, found: ( at Line: 2, Column: 14";
        let text = "CREATE TABLE a (id INT);\nCREATE TABLE (;\n";
        assert_eq!(sql_position(message, text), Some((2, 14)));
        assert_eq!(sql_position("no position", text), None);
        let moved = "CREATE SCHEMA a;\nCREATE TABLE b (id INT);\nCREATE TABLE (;\n";
        assert_eq!(sql_position(message, moved), None);
    }

    #[test]
    fn the_wrong_entry_of_an_asyncapi_document_is_found() {
        let error = anyhow!("some type error");
        for (document, pointer) in [
            (serde_json::json!({ "asyncapi": "2.6.0" }), "/asyncapi"),
            (serde_json::json!({ "asyncapi": "3.0.0", "info": 1 }), "/info"),
            (
                serde_json::json!({
                    "asyncapi": "3.0.0",
                    "info": { "title": "A", "version": "1" },
                    "servers": { "a/b": { "host": 1 } }
                }),
                "/servers/a~1b",
            ),
        ] {
            assert_eq!(in_asyncapi(&document, &error), pointer);
        }
    }
}
