//! Code generation from `OpenAPI` and `AsyncAPI` schemas

mod asyncapi;
mod base;
pub mod common;
mod elixir;
mod engine;
pub mod formatters;
mod graphql;
mod openapi;
mod openapi_3_0;
mod openrpc;
mod php;
mod php_dto;
mod protobuf;
mod rendered;
mod schema_index;
pub mod sql;
pub mod ts_schema;

pub use asyncapi::{Protocol, detect_primary_protocol, generate_project_from_asyncapi, parse_asyncapi_schema};
pub use base::OpenApiGenerator;
pub use elixir::ElixirGenerator;
pub(crate) use engine::spec_name;
pub use engine::{
    Artifacts, CodegenEngine, CodegenOutcome, CodegenRequest, CodegenTargetKind, GeneratedAsset, Rendered, SchemaKind,
};
pub use formatters::{Formatter, HeaderMetadata, Import, PythonFormatter, RubyFormatter, Section, TypeScriptFormatter};
pub use graphql::{
    GraphQLArgument, GraphQLDirective, GraphQLEnumValue, GraphQLField, GraphQLInputField, GraphQLSchema, GraphQLType,
    TypeKind, generate_elixir_graphql, generate_php_graphql, generate_python_graphql, generate_ruby_graphql,
    generate_rust_graphql, generate_typescript_graphql, parse_graphql_schema, parse_graphql_sdl,
    parse_graphql_sdl_string,
};
pub use openapi::{generate_from_openapi, generate_project_from_openapi, parse_openapi_schema};
pub use openrpc::generate_project_from_openrpc;
pub use php::PhpGenerator;
pub use php_dto::PhpDtoGenerator;
pub use protobuf::{
    EnumDef, EnumValue, FieldDef, FieldLabel, MessageDef, MethodDef, ProtoType, ProtobufError, ProtobufGenerator,
    ProtobufSchema, ProtobufTarget, generate_elixir_protobuf, generate_php_protobuf, generate_python_protobuf,
    generate_ruby_protobuf, generate_typescript_protobuf, parse_proto_schema, parse_proto_schema_string,
};
pub use rendered::{FileOwner, RenderedFile};
pub use schema_index::SchemaRegistry;

/// Supported target languages for code generation
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetLanguage {
    Python,
    TypeScript,
    Rust,
    Ruby,
    Php,
    Elixir,
}

/// DTO configuration per language.
#[derive(Debug, Clone)]
pub struct DtoConfig {
    pub python: PythonDtoStyle,
    pub node: NodeDtoStyle,
    pub ruby: RubyDtoStyle,
    pub rust: RustDtoStyle,
    pub php: PhpDtoStyle,
    pub elixir: ElixirDtoStyle,
}

impl Default for DtoConfig {
    fn default() -> Self {
        Self {
            python: PythonDtoStyle::Dataclass,
            node: NodeDtoStyle::Zod,
            ruby: RubyDtoStyle::DrySchema,
            rust: RustDtoStyle::SerdeStruct,
            php: PhpDtoStyle::ReadonlyClass,
            elixir: ElixirDtoStyle::Typespecs,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PythonDtoStyle {
    Dataclass,
    Msgspec,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeDtoStyle {
    Zod,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RubyDtoStyle {
    DrySchema,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RustDtoStyle {
    SerdeStruct,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhpDtoStyle {
    ReadonlyClass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElixirDtoStyle {
    Typespecs,
}
