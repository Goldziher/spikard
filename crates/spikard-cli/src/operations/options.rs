//! Closed option sets, each defined once and with one spelling per value.
//!
//! The variants of the wire enums carry no doc comments: a documented variant would turn the plain
//! `enum` list in the MCP tool schemas into a list of alternatives.

use crate::codegen::TargetLanguage;
use crate::coordinates::{self, PackageCoordinate};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use std::fmt;

/// A language that the CLI scaffolds projects and generates code for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum, Serialize, Deserialize)]
#[value(rename_all = "lower")]
#[serde(rename_all = "lowercase")]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub enum Language {
    #[default]
    Python,
    TypeScript,
    Rust,
    Ruby,
    #[value(help = "Preview: the generated code may change in any release")]
    Php,
    #[value(help = "Preview: the generated code may change in any release")]
    Elixir,
}

impl Language {
    /// Every language, in report order.
    pub const ALL: [Self; 6] = [
        Self::Python,
        Self::TypeScript,
        Self::Rust,
        Self::Ruby,
        Self::Php,
        Self::Elixir,
    ];

    /// Published package of the language.
    #[must_use]
    pub const fn coordinate(self) -> PackageCoordinate {
        match self {
            Self::Python => coordinates::PYTHON,
            Self::TypeScript => coordinates::TYPESCRIPT,
            Self::Rust => coordinates::RUST,
            Self::Ruby => coordinates::RUBY,
            Self::Php => coordinates::PHP,
            Self::Elixir => coordinates::ELIXIR,
        }
    }

    /// Spelling of the language in options and results.
    #[must_use]
    pub const fn id(self) -> &'static str {
        self.coordinate().id
    }

    /// DTO styles that belong to the language.
    #[must_use]
    pub const fn dto_styles(self) -> &'static [DtoStyle] {
        match self {
            Self::Python => &[DtoStyle::Dataclass, DtoStyle::Msgspec],
            Self::TypeScript => &[DtoStyle::Zod],
            Self::Rust => &[DtoStyle::Serde],
            Self::Ruby => &[DtoStyle::DrySchema],
            Self::Php => &[DtoStyle::ReadonlyClass],
            Self::Elixir => &[],
        }
    }

    /// Extension of the source files that are generated for the language.
    #[must_use]
    pub const fn file_extension(self) -> &'static str {
        match self {
            Self::Python => "py",
            Self::TypeScript => "ts",
            Self::Rust => "rs",
            Self::Ruby => "rb",
            Self::Php => "php",
            Self::Elixir => "ex",
        }
    }
}

impl fmt::Display for Language {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.coordinate().name)
    }
}

impl From<Language> for TargetLanguage {
    fn from(language: Language) -> Self {
        match language {
            Language::Python => Self::Python,
            Language::TypeScript => Self::TypeScript,
            Language::Rust => Self::Rust,
            Language::Ruby => Self::Ruby,
            Language::Php => Self::Php,
            Language::Elixir => Self::Elixir,
        }
    }
}

/// Kind of schema that code is generated from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub enum SpecInput {
    Openapi,
    Asyncapi,
    Openrpc,
    Graphql,
    Protobuf,
    Sql,
}

impl SpecInput {
    /// Every kind, in report order.
    pub const ALL: [Self; 6] = [
        Self::Openapi,
        Self::Asyncapi,
        Self::Openrpc,
        Self::Graphql,
        Self::Protobuf,
        Self::Sql,
    ];

    /// Spelling of the kind in options and results.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Openapi => "openapi",
            Self::Asyncapi => "asyncapi",
            Self::Openrpc => "openrpc",
            Self::Graphql => "graphql",
            Self::Protobuf => "protobuf",
            Self::Sql => "sql",
        }
    }

    /// Subcommand of `spikard generate`, and table in `spikard.toml`, that reads the kind.
    #[must_use]
    pub const fn generator(self) -> &'static str {
        match self {
            Self::Openrpc => "jsonrpc",
            _ => self.id(),
        }
    }

    /// Languages whose generator reads the kind. For `AsyncAPI`, the preview languages have none.
    #[must_use]
    pub const fn languages(self) -> &'static [Language] {
        match self {
            Self::Asyncapi => &[Language::Python, Language::TypeScript, Language::Rust, Language::Ruby],
            _ => &Language::ALL,
        }
    }
}

impl fmt::Display for SpecInput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Openapi => "OpenAPI",
            Self::Asyncapi => "AsyncAPI",
            Self::Openrpc => "OpenRPC",
            Self::Graphql => "GraphQL",
            Self::Protobuf => "Protobuf",
            Self::Sql => "SQL",
        })
    }
}

/// How request and response models are declared; each value belongs to one language.
///
/// `dataclass` and `msgspec` belong to Python, `zod` to TypeScript, `dry-schema` to Ruby, `serde` to
/// Rust and `readonly-class` to PHP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub enum DtoStyle {
    Dataclass,
    Msgspec,
    Zod,
    DrySchema,
    Serde,
    ReadonlyClass,
}

impl fmt::Display for DtoStyle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Dataclass => "dataclass",
            Self::Msgspec => "msgspec",
            Self::Zod => "zod",
            Self::DrySchema => "dry-schema",
            Self::Serde => "serde",
            Self::ReadonlyClass => "readonly-class",
        })
    }
}

/// Part of a GraphQL schema to generate code for. `rbs` generates type signatures and exists for Ruby
/// only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum, Serialize, Deserialize)]
#[value(rename_all = "lower")]
#[serde(rename_all = "lowercase")]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub enum GraphqlTarget {
    #[default]
    All,
    Types,
    Resolvers,
    Schema,
    Rbs,
}

impl GraphqlTarget {
    /// Spelling of the value in options and in the code generation engine.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Types => "types",
            Self::Resolvers => "resolvers",
            Self::Schema => "schema",
            Self::Rbs => "rbs",
        }
    }
}

/// Part of a Protobuf schema to generate code for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum, Serialize, Deserialize)]
#[value(rename_all = "lower")]
#[serde(rename_all = "lowercase")]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub enum ProtobufTarget {
    #[default]
    All,
    Messages,
    Services,
}

impl ProtobufTarget {
    /// Spelling of the value in options and in the code generation engine.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Messages => "messages",
            Self::Services => "services",
        }
    }
}

/// SQL dialect of the schema and the queries. Use `postgresql` for engines that share its syntax, such
/// as `CockroachDB` and Redshift, and `mysql` for `MariaDB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum, Serialize, Deserialize)]
#[value(rename_all = "lower")]
#[serde(rename_all = "lowercase")]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub enum SqlDialect {
    #[default]
    PostgreSql,
    MySql,
    Sqlite,
    MsSql,
    Oracle,
    Snowflake,
}

impl From<SqlDialect> for scythe_core::dialect::SqlDialect {
    fn from(dialect: SqlDialect) -> Self {
        match dialect {
            SqlDialect::PostgreSql => Self::PostgreSQL,
            SqlDialect::MySql => Self::MySQL,
            SqlDialect::Sqlite => Self::SQLite,
            SqlDialect::MsSql => Self::MsSql,
            SqlDialect::Oracle => Self::Oracle,
            SqlDialect::Snowflake => Self::Snowflake,
        }
    }
}

/// How SQL decimals appear in JSON: `string-pattern` is lossless, `number` loses precision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub enum DecimalMode {
    #[default]
    StringPattern,
    Number,
}

impl From<DecimalMode> for spikard_codegen::sql::DecimalMode {
    fn from(mode: DecimalMode) -> Self {
        match mode {
            DecimalMode::StringPattern => Self::StringPattern,
            DecimalMode::Number => Self::Number,
        }
    }
}

/// Transport of the MCP server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
#[value(rename_all = "lower")]
pub enum Transport {
    #[default]
    Stdio,
    Http,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every value has the same spelling on the command line and in JSON, and no aliases.
    fn assert_one_spelling<T: ValueEnum + Serialize + fmt::Debug>(expected: &[&str]) {
        let mut spellings = Vec::new();
        for value in T::value_variants() {
            let argument = value.to_possible_value().expect("no value is hidden");
            let names: Vec<&str> = argument.get_name_and_aliases().collect();
            assert_eq!(names.len(), 1, "{value:?} has aliases");
            assert_eq!(serde_json::to_value(value).expect("serialize"), names[0], "{value:?}");
            spellings.push(names[0].to_string());
        }
        assert_eq!(spellings, expected);
    }

    #[test]
    fn options_have_one_spelling() {
        assert_one_spelling::<Language>(&["python", "typescript", "rust", "ruby", "php", "elixir"]);
        assert_one_spelling::<DtoStyle>(&["dataclass", "msgspec", "zod", "dry-schema", "serde", "readonly-class"]);
        assert_one_spelling::<GraphqlTarget>(&["all", "types", "resolvers", "schema", "rbs"]);
        assert_one_spelling::<ProtobufTarget>(&["all", "messages", "services"]);
        assert_one_spelling::<SqlDialect>(&["postgresql", "mysql", "sqlite", "mssql", "oracle", "snowflake"]);
        assert_one_spelling::<DecimalMode>(&["string-pattern", "number"]);
    }

    #[test]
    fn engine_spellings_match_the_options() {
        for language in Language::ALL {
            assert_eq!(serde_json::to_value(language).expect("serialize"), language.id());
        }
        for target in GraphqlTarget::value_variants() {
            assert_eq!(serde_json::to_value(target).expect("serialize"), target.as_str());
        }
        for target in ProtobufTarget::value_variants() {
            assert_eq!(serde_json::to_value(target).expect("serialize"), target.as_str());
        }
        for style in DtoStyle::value_variants() {
            assert_eq!(serde_json::to_value(style).expect("serialize"), style.to_string());
        }
    }
}
