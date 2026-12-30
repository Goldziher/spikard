//! Finds the place in a schema that an error of a generator is about.
//!
//! Some parsers report a position, and some errors only quote the construct. The location of a diagnostic is
//! the closest place that can be told from either, at worst the start of the document.

use super::error::{find, line_and_column, position};
use super::options::SpecInput;
use super::spec;
use crate::codegen::{CodegenRequest, CodegenTargetKind, ProtobufError, SchemaKind};
use crate::workspace::Workspace;
use scythe_core::analyzer::analyze;
use scythe_core::catalog::Catalog;
use scythe_core::dialect::SqlDialect;
use scythe_core::parser::parse_query_with_dialect;
use serde::Serialize;
use spikard_codegen::CodegenError;
use spikard_codegen::frontend::{asyncapi, openapi, openrpc};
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
    if let CodegenTargetKind::Protobuf { include_paths, .. } = &request.target {
        return in_proto(path, include_paths, error);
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
    if let Some(position) = position(error) {
        return SpecLocation::at_line(path, position);
    }
    if kind == SpecInput::Graphql && !text.trim_start().starts_with('{') {
        return SpecLocation::at_line(path, duplicate_definition(text, error).unwrap_or(START));
    }
    let Some(document) = spec::document(text) else {
        return SpecLocation::at_line(path, START);
    };
    // The front end reads the document again, because the errors of the preview generators have no pointer.
    let parsed = match kind {
        SpecInput::Openapi => openapi::parse(text),
        SpecInput::Asyncapi => asyncapi::parse(text),
        SpecInput::Openrpc => openrpc::parse(text),
        SpecInput::Graphql => {
            let pointer = ["/__schema", "/data/__schema"]
                .into_iter()
                .find(|pointer| document.pointer(pointer).is_some());
            return SpecLocation::at_pointer(path, pointer.unwrap_or_default().to_string());
        }
        SpecInput::Protobuf | SpecInput::Sql => return SpecLocation::at_line(path, START),
    };
    let pointer = match parsed {
        Err(CodegenError::InvalidSpec { pointer, .. }) => pointer,
        Err(CodegenError::UnsupportedSpecVersion(_)) => format!("/{}", kind.id()),
        Err(CodegenError::UnsupportedProtocol { channel, .. }) => format!("/channels/{}", escaped(&channel)),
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

/// The compiler starts its message with the name that imports give the file, the line and the column.
fn in_proto(path: &Path, include_paths: &[PathBuf], error: &anyhow::Error) -> SpecLocation {
    let place = match find::<ProtobufError>(error) {
        Some(ProtobufError::UnsupportedSyntax { file }) => {
            let file = proto_file(path, include_paths, file);
            let position = syntax_declaration(&std::fs::read_to_string(&file).unwrap_or_default());
            return SpecLocation::at_line(&file, position.unwrap_or(START));
        }
        Some(ProtobufError::Invalid { detail }) => proto_position(detail),
        Some(ProtobufError::Import { source }) => proto_position(&source.to_string()),
        _ => None,
    };
    place.map_or_else(
        || {
            let proto = std::fs::read_to_string(path).unwrap_or_default();
            SpecLocation::at_line(path, refused_import(&proto, error).unwrap_or(START))
        },
        |(name, position)| SpecLocation::at_line(&proto_file(path, include_paths, &name), position),
    )
}

/// Position of the import that was refused, because the refusal has none.
fn refused_import(proto: &str, error: &anyhow::Error) -> Option<(u64, u64)> {
    let import = error.chain().find_map(|cause| {
        let message = cause.to_string();
        let (import, _) = message.strip_prefix("Refused the import \"")?.split_once('"')?;
        Some(format!("\"{import}\""))
    })?;
    let (index, line) = proto
        .lines()
        .enumerate()
        .find(|(_, line)| line.trim_start().starts_with("import") && line.contains(&import))?;
    Some((number(index + 1), indentation(line) + 1))
}

fn syntax_declaration(proto: &str) -> Option<(u64, u64)> {
    let (index, line) = proto
        .lines()
        .enumerate()
        .find(|(_, line)| line.trim_start().starts_with("syntax"))?;
    Some((number(index + 1), indentation(line) + 1))
}

/// The file and the position in a message such as `api.proto:4:14: expected an integer`.
fn proto_position(message: &str) -> Option<(String, (u64, u64))> {
    let (place, _) = message.split_once(": ")?;
    let mut parts = place.rsplitn(3, ':');
    let (column, line, name) = (parts.next()?, parts.next()?, parts.next()?);
    Some((name.to_string(), line_and_column(line, column)?))
}

/// The file that an import calls `name`, which the compiler searched next to the schema and in the include
/// directories.
fn proto_file(path: &Path, include_paths: &[PathBuf], name: &str) -> PathBuf {
    path.parent()
        .into_iter()
        .chain(include_paths.iter().map(PathBuf::as_path))
        .map(|directory| directory.join(name))
        .find(|file| file.is_file())
        .unwrap_or_else(|| path.to_path_buf())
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
        let error = anyhow!("outside").context("Refused the import \"../a.proto\"");
        assert_eq!(refused_import(text, &error), Some((3, 1)));
        assert_eq!(refused_import(text, &anyhow!("import 'b.proto' not found")), None);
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
    fn a_position_is_read_from_the_message_of_the_proto_compiler() {
        let message = "common/note.proto:4:14: expected an integer, but found 'first'";
        assert_eq!(
            proto_position(message),
            Some(("common/note.proto".to_string(), (4, 14)))
        );
        assert_eq!(proto_position("import 'missing.proto' not found"), None);
    }
}
