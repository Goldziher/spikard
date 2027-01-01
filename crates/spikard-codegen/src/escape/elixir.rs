//! Elixir 1.14 and later.

use super::names::{Case, Naming, with_underscore};
use super::{Escaped, IdentifierKind, text};

pub(super) const NAMING: Naming = Naming {
    case,
    is_reserved,
    rename: with_underscore,
};

/// Keywords, and special forms and macros that a function cannot have the name of.
const KEYWORDS: &[&str] = &[
    "after", "alias", "and", "case", "catch", "cond", "def", "defp", "do", "else", "end", "false", "fn", "for", "if",
    "import", "in", "nil", "not", "or", "quote", "receive", "require", "rescue", "self", "super", "true", "try",
    "unless", "unquote", "use", "when", "with",
];

/// Functions and macros of `Kernel`, which every module imports. A local function with such a name makes a call to
/// it ambiguous.
const KERNEL: &[&str] = &[
    "abs",
    "alias!",
    "apply",
    "binary_part",
    "binary_slice",
    "binding",
    "bit_size",
    "byte_size",
    "ceil",
    "dbg",
    "defdelegate",
    "defexception",
    "defguard",
    "defimpl",
    "defmacro",
    "defmodule",
    "defoverridable",
    "defprotocol",
    "defstruct",
    "destructure",
    "div",
    "elem",
    "exit",
    "floor",
    "get_and_update_in",
    "get_in",
    "hd",
    "inspect",
    "is_atom",
    "is_binary",
    "is_bitstring",
    "is_boolean",
    "is_exception",
    "is_float",
    "is_function",
    "is_integer",
    "is_list",
    "is_map",
    "is_map_key",
    "is_nil",
    "is_number",
    "is_pid",
    "is_port",
    "is_reference",
    "is_struct",
    "is_tuple",
    "length",
    "macro_exported?",
    "make_ref",
    "map_size",
    "match?",
    "max",
    "min",
    "node",
    "pop_in",
    "put_elem",
    "put_in",
    "raise",
    "rem",
    "reraise",
    "round",
    "send",
    "sigil_r",
    "spawn",
    "spawn_link",
    "spawn_monitor",
    "struct",
    "tap",
    "then",
    "throw",
    "tl",
    "to_charlist",
    "to_string",
    "trunc",
    "tuple_size",
    "update_in",
    "var!",
];

/// Modules that a generated one would replace or hide.
const TYPES: &[&str] = &[
    "Access",
    "Agent",
    "Application",
    "Atom",
    "Base",
    "Code",
    "Date",
    "DateTime",
    "Enum",
    "Enumerable",
    "Exception",
    "File",
    "Float",
    "Function",
    "GenServer",
    "Inspect",
    "Integer",
    "Kernel",
    "Keyword",
    "List",
    "Macro",
    "Map",
    "MapSet",
    "Module",
    "Node",
    "Path",
    "Port",
    "Process",
    "Protocol",
    "Range",
    "Record",
    "Regex",
    "Registry",
    "Stream",
    "String",
    "Supervisor",
    "System",
    "Task",
    "Time",
    "Tuple",
    "Version",
];

/// Module attributes that the compiler gives a meaning.
const ATTRIBUTES: &[&str] = &[
    "after_compile",
    "after_verify",
    "before_compile",
    "behaviour",
    "callback",
    "compile",
    "deprecated",
    "derive",
    "dialyzer",
    "doc",
    "enforce_keys",
    "external_resource",
    "file",
    "impl",
    "macrocallback",
    "moduledoc",
    "nifs",
    "on_definition",
    "on_load",
    "opaque",
    "optional_callbacks",
    "spec",
    "type",
    "typedoc",
    "typep",
    "vsn",
];

const fn case(kind: IdentifierKind) -> Case {
    match kind {
        IdentifierKind::Type => Case::Pascal,
        IdentifierKind::Function | IdentifierKind::Variable | IdentifierKind::Constant | IdentifierKind::Variant => {
            Case::Snake
        }
    }
}

fn is_reserved(name: &str, kind: IdentifierKind) -> bool {
    KEYWORDS.contains(&name)
        || (kind == IdentifierKind::Function && KERNEL.contains(&name))
        || (kind == IdentifierKind::Type && TYPES.contains(&name))
        || (kind == IdentifierKind::Constant && ATTRIBUTES.contains(&name))
}

/// `text` as an identifier. A reserved word gets an underscore: `end` is `end_`. A constant is the
/// name of a module attribute, without the `@`.
#[must_use]
pub fn identifier(text: &str, kind: IdentifierKind) -> Escaped {
    NAMING.identifier(text, kind, None)
}

/// `text` as a string literal in double quotes, without interpolation.
#[must_use]
pub fn string_literal(text: &str) -> Escaped {
    text::double_quoted(text, &['#'], text::braced_code_point)
}

/// `text` as `#` comments.
#[must_use]
pub fn comment(text: &str, indent: usize) -> Escaped {
    text::line_comment(text, indent, "#", str::to_owned)
}

/// `text` as a heredoc for `@doc` or `@moduledoc` that contains no doctest.
#[must_use]
pub fn docstring(text: &str, indent: usize) -> Escaped {
    let lines: Vec<String> = std::iter::once("\"\"\"".to_owned())
        .chain(text::lines(text).iter().map(|line| heredoc_line(line)))
        .chain(["\"\"\"".to_owned()])
        .collect();
    Escaped(text::join(&lines, indent))
}

fn heredoc_line(line: &str) -> String {
    let prompt = line.trim_start();
    let line = if prompt.starts_with("iex>") || prompt.starts_with("iex(") {
        format!("{}\\{prompt}", &line[..line.len() - prompt.len()])
    } else {
        line.to_owned()
    };
    line.replace('\\', "\\\\")
        .replace("#{", "\\#{")
        .replace("\"\"\"", "\\\"\\\"\\\"")
}

#[cfg(test)]
mod tests {
    use super::{comment, docstring, identifier, string_literal};
    use crate::escape::IdentifierKind;

    #[test]
    fn identifiers_follow_the_naming_convention() {
        for (kind, expected) in [
            (IdentifierKind::Type, "UserId"),
            (IdentifierKind::Function, "user_id"),
            (IdentifierKind::Variable, "user_id"),
            (IdentifierKind::Constant, "user_id"),
            (IdentifierKind::Variant, "user_id"),
        ] {
            assert_eq!(identifier("user-id", kind).as_str(), expected);
        }
    }

    #[test]
    fn reserved_words_get_an_underscore() {
        for (text, kind, expected) in [
            ("end", IdentifierKind::Variable, "end_"),
            ("receive", IdentifierKind::Function, "receive_"),
            ("string", IdentifierKind::Type, "String_"),
            ("string", IdentifierKind::Variable, "string"),
            ("type", IdentifierKind::Constant, "type_"),
            ("type", IdentifierKind::Variable, "type"),
        ] {
            assert_eq!(identifier(text, kind).as_str(), expected);
        }
    }

    #[test]
    fn string_literals_do_not_interpolate() {
        assert_eq!(
            string_literal("\"a\\\n#{b}\0\u{202e}é").as_str(),
            r#""\"a\\\n\#{b}\u{0}\u{202e}é""#
        );
    }

    #[test]
    fn every_line_of_a_comment_is_marked() {
        assert_eq!(comment("one\r\ntwo", 2).as_str(), "# one\n  # two");
    }

    #[test]
    fn docstrings_cannot_be_closed_or_run_by_their_text() {
        assert_eq!(
            docstring("a \"\"\" b\n\n#{c} \\n\n  iex> d()", 2).as_str(),
            "\"\"\"\n  a \\\"\\\"\\\" b\n\n  \\#{c} \\\\n\n    \\\\iex> d()\n  \"\"\""
        );
    }
}
