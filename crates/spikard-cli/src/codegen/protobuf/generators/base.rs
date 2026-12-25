//! Shared utilities and helpers for Protobuf code generators.
//!
//! This module provides common functionality used across language-specific Protobuf
//! generators, including type mapping, identifier sanitization, and formatting utilities.

use crate::codegen::protobuf::schema::{FieldDef, FieldLabel, ProtoType, ProtobufSchema};
use spikard_codegen::escape::{IdentifierKind, Language};
use std::collections::BTreeSet;

/// Map a protobuf type to a language-specific type string
///
/// # Arguments
/// * `proto_type` - The protobuf type to map
/// * `language` - Target language ("python", "typescript", "rust", "ruby", "php")
/// * `is_optional` - Whether the field is optional
/// * `is_repeated` - Whether the field is repeated (list)
///
/// # Examples
/// ```ignore
/// assert_eq!(map_proto_type_to_language(&ProtoType::String, "python", false, false), "str");
/// assert_eq!(map_proto_type_to_language(&ProtoType::String, "python", true, false), "Optional[str]");
/// assert_eq!(map_proto_type_to_language(&ProtoType::String, "python", false, true), "list[str]");
/// ```
#[allow(dead_code)]
#[must_use]
#[allow(clippy::too_many_lines, reason = "one flat sequence of cases")]
pub fn map_proto_type_to_language(
    proto_type: &ProtoType,
    language: &str,
    is_optional: bool,
    is_repeated: bool,
) -> String {
    if let ProtoType::Map(key, value) = proto_type {
        return map_type(key, value, language);
    }
    let declared = declared_type_name(proto_type, language);
    let base_type = match (proto_type, language) {
        (ProtoType::Message(_) | ProtoType::Enum(_), _) => declared.as_str(),

        (ProtoType::Double, "python") => "float",
        (ProtoType::Float, "python") => "float",
        (ProtoType::Int32, "python") => "int",
        (ProtoType::Int64, "python") => "int",
        (ProtoType::Uint32, "python") => "int",
        (ProtoType::Uint64, "python") => "int",
        (ProtoType::Sint32, "python") => "int",
        (ProtoType::Sint64, "python") => "int",
        (ProtoType::Fixed32, "python") => "int",
        (ProtoType::Fixed64, "python") => "int",
        (ProtoType::Sfixed32, "python") => "int",
        (ProtoType::Sfixed64, "python") => "int",
        (ProtoType::Bool, "python") => "bool",
        (ProtoType::String, "python") => "str",
        (ProtoType::Bytes, "python") => "bytes",

        (ProtoType::Double, "typescript") => "number",
        (ProtoType::Float, "typescript") => "number",
        (ProtoType::Int32, "typescript") => "number",
        (ProtoType::Int64, "typescript") => "bigint",
        (ProtoType::Uint32, "typescript") => "number",
        (ProtoType::Uint64, "typescript") => "bigint",
        (ProtoType::Sint32, "typescript") => "number",
        (ProtoType::Sint64, "typescript") => "bigint",
        (ProtoType::Fixed32, "typescript") => "number",
        (ProtoType::Fixed64, "typescript") => "bigint",
        (ProtoType::Sfixed32, "typescript") => "number",
        (ProtoType::Sfixed64, "typescript") => "bigint",
        (ProtoType::Bool, "typescript") => "boolean",
        (ProtoType::String, "typescript") => "string",
        (ProtoType::Bytes, "typescript") => "Buffer | Uint8Array",

        (ProtoType::Double, "rust") => "f64",
        (ProtoType::Float, "rust") => "f32",
        (ProtoType::Int32, "rust") => "i32",
        (ProtoType::Int64, "rust") => "i64",
        (ProtoType::Uint32, "rust") => "u32",
        (ProtoType::Uint64, "rust") => "u64",
        (ProtoType::Sint32, "rust") => "i32",
        (ProtoType::Sint64, "rust") => "i64",
        (ProtoType::Fixed32, "rust") => "u32",
        (ProtoType::Fixed64, "rust") => "u64",
        (ProtoType::Sfixed32, "rust") => "i32",
        (ProtoType::Sfixed64, "rust") => "i64",
        (ProtoType::Bool, "rust") => "bool",
        (ProtoType::String, "rust") => "String",
        (ProtoType::Bytes, "rust") => "Vec<u8>",

        (ProtoType::Double, "ruby") => "Float",
        (ProtoType::Float, "ruby") => "Float",
        (ProtoType::Int32, "ruby") => "Integer",
        (ProtoType::Int64, "ruby") => "Integer",
        (ProtoType::Uint32, "ruby") => "Integer",
        (ProtoType::Uint64, "ruby") => "Integer",
        (ProtoType::Sint32, "ruby") => "Integer",
        (ProtoType::Sint64, "ruby") => "Integer",
        (ProtoType::Fixed32, "ruby") => "Integer",
        (ProtoType::Fixed64, "ruby") => "Integer",
        (ProtoType::Sfixed32, "ruby") => "Integer",
        (ProtoType::Sfixed64, "ruby") => "Integer",
        (ProtoType::Bool, "ruby") => "Boolean",
        (ProtoType::String, "ruby") => "String",
        (ProtoType::Bytes, "ruby") => "String",

        (ProtoType::Double, "php") => "float",
        (ProtoType::Float, "php") => "float",
        (ProtoType::Int32, "php") => "int",
        (ProtoType::Int64, "php") => "int",
        (ProtoType::Uint32, "php") => "int",
        (ProtoType::Uint64, "php") => "int",
        (ProtoType::Sint32, "php") => "int",
        (ProtoType::Sint64, "php") => "int",
        (ProtoType::Fixed32, "php") => "int",
        (ProtoType::Fixed64, "php") => "int",
        (ProtoType::Sfixed32, "php") => "int",
        (ProtoType::Sfixed64, "php") => "int",
        (ProtoType::Bool, "php") => "bool",
        (ProtoType::String, "php") => "string",
        (ProtoType::Bytes, "php") => "string",

        _ => "mixed",
    };

    if is_repeated {
        match language {
            "python" => format!("list[{base_type}]"),
            "typescript" => format!("{base_type}[]"),
            "rust" => format!("Vec<{base_type}>"),
            "ruby" => format!("Array<{base_type}>"),
            "php" => "array".to_string(),
            _ => format!("list[{base_type}]"),
        }
    } else if is_optional {
        match language {
            "python" => format!("Optional[{base_type}]"),
            "typescript" => format!("{base_type} | null"),
            "rust" => format!("Option<{base_type}>"),
            "ruby" => format!("{base_type}?"),
            "php" => format!("?{base_type}"),
            _ => format!("Optional[{base_type}]"),
        }
    } else {
        base_type.to_string()
    }
}

/// The dictionary type of `language`. A map is never optional or repeated.
fn map_type(key: &ProtoType, value: &ProtoType, language: &str) -> String {
    let key = map_proto_type_to_language(key, language, false, false);
    let value = map_proto_type_to_language(value, language, false, false);
    match language {
        "typescript" => format!("Map<{key}, {value}>"),
        "rust" => format!("std::collections::HashMap<{key}, {value}>"),
        "ruby" => format!("Hash{{{key} => {value}}}"),
        "php" => "array".to_string(),
        _ => format!("dict[{key}, {value}]"),
    }
}

/// The declaration a message or enum type refers to. A qualified name refers to its last segment.
fn declared_type_name(proto_type: &ProtoType, language: &str) -> String {
    let (ProtoType::Message(name) | ProtoType::Enum(name)) = proto_type else {
        return String::new();
    };
    let name = name.rsplit('.').next().unwrap_or(name);
    Language::ALL
        .into_iter()
        .find(|candidate| candidate.as_str() == language)
        .map_or_else(
            || name.to_string(),
            |language| language.identifier(name, IdentifierKind::Type).to_string(),
        )
}

/// Whether the value of a singular field can be absent. A message field always has presence in
/// Protobuf, also without a label.
pub(crate) const fn has_presence(field: &FieldDef) -> bool {
    match field.label {
        FieldLabel::Optional => true,
        FieldLabel::Repeated => false,
        FieldLabel::None => matches!(field.field_type, ProtoType::Message(_)),
    }
}

/// The messages that the services of `schema` receive and return, spelled with `spell`.
pub(crate) fn service_message_types(schema: &ProtobufSchema, spell: impl Fn(&str) -> String) -> BTreeSet<String> {
    schema
        .services
        .values()
        .flat_map(|service| &service.methods)
        .flat_map(|method| [spell(&method.input_type), spell(&method.output_type)])
        .collect()
}

/// Indent code by a specified number of spaces
#[allow(dead_code)]
#[must_use]
pub fn indent(code: &str, spaces: usize) -> String {
    let indent_str = " ".repeat(spaces);
    code.lines()
        .map(|line| {
            if line.is_empty() {
                String::new()
            } else {
                format!("{indent_str}{line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Comment style for different languages
#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub enum CommentStyle {
    Hash,
    DoubleSlash,
}

/// Generate standardized file header with auto-generation warning
///
/// # Arguments
/// * `comment_style` - The comment style to use
/// * `additional_lines` - Additional language-specific header lines (e.g., shebang, `frozen_string_literal`)
#[allow(dead_code)]
#[must_use]
pub fn generate_file_header(comment_style: CommentStyle, additional_lines: &[&str]) -> String {
    let mut header = String::new();

    for line in additional_lines {
        header.push_str(line);
        header.push('\n');
    }

    let comment = match comment_style {
        CommentStyle::Hash => "#",
        CommentStyle::DoubleSlash => "//",
    };

    header.push_str(&format!("{comment} DO NOT EDIT - Auto-generated by Spikard CLI\n"));
    header.push_str(&format!("{comment}\n"));
    header.push_str(&format!(
        "{comment} This file was automatically generated from your Protobuf schema.\n"
    ));
    header.push_str(&format!(
        "{comment} Any manual changes will be overwritten on the next generation.\n"
    ));

    header
}

/// Generate package comment
#[allow(dead_code)]
#[must_use]
pub fn generate_package_comment(package: Option<&String>, comment_marker: &str) -> String {
    if let Some(pkg) = package {
        format!("\n{comment_marker} Package: {pkg}\n\n")
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_map_proto_type_python() {
        assert_eq!(
            map_proto_type_to_language(&ProtoType::String, "python", false, false),
            "str"
        );
        assert_eq!(
            map_proto_type_to_language(&ProtoType::Int32, "python", false, false),
            "int"
        );
        assert_eq!(
            map_proto_type_to_language(&ProtoType::Bool, "python", false, false),
            "bool"
        );
        assert_eq!(
            map_proto_type_to_language(&ProtoType::Bytes, "python", false, false),
            "bytes"
        );
    }

    #[test]
    fn test_map_proto_type_python_optional() {
        assert_eq!(
            map_proto_type_to_language(&ProtoType::String, "python", true, false),
            "Optional[str]"
        );
        assert_eq!(
            map_proto_type_to_language(&ProtoType::Int32, "python", true, false),
            "Optional[int]"
        );
    }

    #[test]
    fn test_map_proto_type_python_repeated() {
        assert_eq!(
            map_proto_type_to_language(&ProtoType::String, "python", false, true),
            "list[str]"
        );
        assert_eq!(
            map_proto_type_to_language(&ProtoType::Int32, "python", false, true),
            "list[int]"
        );
    }

    #[test]
    fn a_map_has_the_dictionary_type_of_the_language() {
        let map = ProtoType::Map(
            Box::new(ProtoType::String),
            Box::new(ProtoType::Message("Outer_Inner".to_string())),
        );
        for (language, expected) in [
            ("python", "dict[str, OuterInner]"),
            ("typescript", "Map<string, OuterInner>"),
            ("rust", "std::collections::HashMap<String, OuterInner>"),
            ("ruby", "Hash{String => OuterInner}"),
            ("php", "array"),
        ] {
            assert_eq!(map_proto_type_to_language(&map, language, false, false), expected);
        }
    }

    #[test]
    fn a_message_type_has_the_name_of_its_declaration() {
        for (name, language, expected) in [
            ("User", "python", "User"),
            ("example.v1.User", "typescript", "User"),
            ("Option", "rust", "Option_"),
            ("Class", "php", "Class_"),
        ] {
            let message = ProtoType::Message(name.to_string());
            assert_eq!(map_proto_type_to_language(&message, language, false, false), expected);
        }
    }

    #[test]
    fn test_indent() {
        let code = "line1\nline2";
        assert_eq!(indent(code, 4), "    line1\n    line2");
    }

    #[test]
    fn test_indent_empty_lines() {
        let code = "line1\n\nline3";
        assert_eq!(indent(code, 2), "  line1\n\n  line3");
    }

    #[test]
    fn test_generate_file_header_hash() {
        let header = generate_file_header(CommentStyle::Hash, &["#!/usr/bin/env python3"]);
        assert!(header.contains("#!/usr/bin/env python3"));
        assert!(header.contains("# DO NOT EDIT"));
        assert!(header.contains("# This file was automatically generated"));
    }

    #[test]
    fn test_generate_file_header_double_slash() {
        let header = generate_file_header(CommentStyle::DoubleSlash, &[]);
        assert!(header.contains("// DO NOT EDIT"));
        assert!(!header.contains("#"));
    }

    #[test]
    fn test_generate_package_comment() {
        let comment = generate_package_comment(Some(&"example.service".to_string()), "#");
        assert!(comment.contains("# Package: example.service"));
    }

    #[test]
    fn test_generate_package_comment_none() {
        let comment = generate_package_comment(None, "#");
        assert_eq!(comment, "");
    }

    #[test]
    fn a_message_field_has_presence_without_a_label() {
        let field = |field_type: ProtoType, label: FieldLabel| FieldDef {
            name: "value".to_string(),
            number: 1,
            field_type,
            label,
            oneof: None,
            description: None,
        };
        let message = || ProtoType::Message("Address".to_string());
        assert!(has_presence(&field(message(), FieldLabel::None)));
        assert!(has_presence(&field(message(), FieldLabel::Optional)));
        assert!(!has_presence(&field(message(), FieldLabel::Repeated)));
        assert!(has_presence(&field(ProtoType::String, FieldLabel::Optional)));
        assert!(!has_presence(&field(ProtoType::String, FieldLabel::None)));
        assert!(!has_presence(&field(
            ProtoType::Enum("Role".to_string()),
            FieldLabel::None
        )));
    }
}
