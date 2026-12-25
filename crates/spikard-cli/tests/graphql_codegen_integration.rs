#![allow(
    clippy::needless_raw_string_hashes,
    clippy::doc_markdown,
    clippy::uninlined_format_args,
    reason = "GraphQL schemas contain identifiers like ID! that need raw strings"
)]

//! Comprehensive integration tests for GraphQL code generation
//!
//! Tests the full GraphQL schema parsing and code generation pipeline across
//! all supported languages (Rust, Python, TypeScript, Ruby, PHP).

#[path = "support/quality.rs"]
mod quality;

use anyhow::Result;
use quality::QualityValidator;
use spikard_cli::codegen::{
    TargetLanguage, TypeKind, generate_elixir_graphql, generate_php_graphql, generate_python_graphql,
    generate_ruby_graphql, generate_rust_graphql, generate_typescript_graphql, parse_graphql_sdl_string,
};

/// Serializes Rust `validate_all` calls across the integration suite.
///
/// Each Rust-validation test spawns `cargo check` in its own temp dir, but
/// all three share the host `CARGO_HOME` registry cache. Running them
/// concurrently produces "Blocking waiting for file lock on package cache"
/// failures in CI. The mutex is only acquired by Rust-target tests so
/// other-language validations remain parallel.
static RUST_CARGO_VALIDATION_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn test_rust_generate_simple_object_type() -> Result<()> {
    let schema = r#"
        type Query { hello: String! }
        type User {
            id: ID!
            name: String!
            email: String
        }
    "#;

    let result = generate_rust_graphql(schema, "types")?;

    assert!(result.contains("pub struct User"), "User struct not generated");
    assert!(
        result.contains("async_graphql::SimpleObject"),
        "SimpleObject derive missing"
    );
    assert!(result.contains("id"), "id field reference missing");
    assert!(result.contains("name"), "name field reference missing");
    assert!(result.contains("email"), "email field reference missing");
    assert!(
        result.contains("async_graphql::SimpleObject"),
        "async-graphql derive path missing"
    );

    Ok(())
}

#[test]
fn test_rust_generate_enum_type() -> Result<()> {
    let schema = r#"
        enum UserStatus {
            ACTIVE
            INACTIVE
            PENDING
        }
        type Query { userStatus: UserStatus! }
    "#;

    let result = generate_rust_graphql(schema, "types")?;

    assert!(result.contains("async_graphql::Enum"), "Enum derive missing");
    assert!(result.contains("pub enum UserStatus"), "UserStatus enum not generated");
    assert!(
        result.contains("#[graphql(name = \"ACTIVE\")]"),
        "ACTIVE GraphQL rename missing"
    );
    assert!(
        result.contains("#[serde(rename = \"ACTIVE\")]"),
        "ACTIVE serde rename missing"
    );
    assert!(result.contains("Active,"), "Active variant missing");
    assert!(result.contains("Inactive,"), "Inactive variant missing");
    assert!(result.contains("Pending,"), "Pending variant missing");

    Ok(())
}

#[test]
fn test_rust_generate_input_object_type() -> Result<()> {
    let schema = r#"
        input CreateUserInput {
            name: String!
            email: String!
            age: Int
        }
        type Query { dummy: String }
    "#;

    let result = generate_rust_graphql(schema, "types")?;

    assert!(
        result.contains("async_graphql::InputObject"),
        "InputObject derive missing"
    );
    assert!(
        result.contains("pub struct CreateUserInput"),
        "CreateUserInput not generated"
    );
    assert!(result.contains("pub name: String"), "name field missing");
    assert!(result.contains("pub age: Option<i32>"), "nullable age field incorrect");

    Ok(())
}

#[test]
fn test_rust_generate_union_type() -> Result<()> {
    let schema = r#"
        type User { id: ID! name: String! }
        type Post { id: ID! title: String! }
        union SearchResult = User | Post
        type Query { search: SearchResult }
    "#;

    let result = generate_rust_graphql(schema, "types")?;

    assert!(result.contains("async_graphql::Union"), "Union derive missing");
    assert!(
        result.contains("pub enum SearchResult"),
        "SearchResult union not generated"
    );
    assert!(result.contains("User(User)"), "User variant missing");
    assert!(result.contains("Post(Post)"), "Post variant missing");

    Ok(())
}

#[test]
fn test_rust_generated_graphql_validates() -> Result<()> {
    let schema = r#"
        type Query {
            hello: String!
        }

        type User {
            id: ID!
            name: String!
        }
    "#;

    let result = generate_rust_graphql(schema, "all")?;
    let _guard = RUST_CARGO_VALIDATION_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let report = QualityValidator::new(TargetLanguage::Rust)
        .validate_all(&result)
        .expect("Rust GraphQL validation should run");

    assert!(
        report.is_valid(),
        "Rust GraphQL output should validate cleanly: {report}"
    );

    Ok(())
}

#[test]
fn test_rust_generated_graphql_with_interface_validates() -> Result<()> {
    let schema = r#"
        interface Node {
            id: ID!
        }

        type User implements Node {
            id: ID!
            name: String!
        }

        type Query {
            node: Node
        }
    "#;

    let result = generate_rust_graphql(schema, "all")?;
    let _guard = RUST_CARGO_VALIDATION_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let report = QualityValidator::new(TargetLanguage::Rust)
        .validate_all(&result)
        .expect("Rust GraphQL interface validation should run");

    assert!(
        report.is_valid(),
        "Rust GraphQL interface output should validate cleanly: {report}"
    );

    Ok(())
}

#[test]
fn test_rust_generated_graphql_with_subscription_validates() -> Result<()> {
    let schema = r#"
        type Query {
            health: String!
        }

        type Event {
            id: ID!
            message: String!
        }

        type Subscription {
            events: Event!
        }
    "#;

    let result = generate_rust_graphql(schema, "all")?;
    let _guard = RUST_CARGO_VALIDATION_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let report = QualityValidator::new(TargetLanguage::Rust)
        .validate_all(&result)
        .expect("Rust GraphQL subscription validation should run");

    assert!(
        report.is_valid(),
        "Rust GraphQL subscription output should validate cleanly: {report}"
    );

    Ok(())
}

#[test]
fn test_rust_generate_interface_type() -> Result<()> {
    let schema = r#"
        interface Node {
            id: ID!
        }
        type User implements Node {
            id: ID!
            name: String!
        }
        type Query { node: Node }
    "#;

    let result = generate_rust_graphql(schema, "types")?;

    assert!(result.contains("async_graphql::Interface"), "Interface derive missing");
    assert!(result.contains("pub enum Node"), "Node interface not generated");

    Ok(())
}

#[test]
fn test_rust_generate_query_resolvers() -> Result<()> {
    let schema = r#"
        type Query {
            hello: String!
            user(id: ID!): User
            users: [User!]!
        }
        type User {
            id: ID!
            name: String!
        }
    "#;

    let result = generate_rust_graphql(schema, "resolvers")?;

    assert!(result.contains("#[async_graphql::Object]"), "Object derive missing");
    assert!(result.contains("pub struct Query"), "Query struct missing");
    assert!(result.contains("pub async fn hello"), "hello resolver missing");
    assert!(result.contains("pub async fn user"), "user resolver missing");
    assert!(result.contains("pub async fn users"), "users resolver missing");
    assert!(result.contains("Result<"), "Result return type missing");
    assert!(
        result.contains("Err(async_graphql::Error::new(\"not implemented: query `hello`\"))"),
        "query resolvers should use explicit error stubs instead of todo!()"
    );
    assert!(
        !result.contains("todo!("),
        "Rust GraphQL stubs should not panic with todo!()"
    );

    Ok(())
}

#[test]
fn test_rust_generate_mutation_resolvers() -> Result<()> {
    let schema = r#"
        type Query { dummy: String }
        type Mutation {
            createUser(name: String!): User!
            updateUser(id: ID!, name: String!): User
        }
        type User {
            id: ID!
            name: String!
        }
    "#;

    let result = generate_rust_graphql(schema, "resolvers")?;

    assert!(result.contains("pub struct Mutation"), "Mutation struct missing");
    assert!(
        result.contains("pub async fn create_user"),
        "createUser resolver missing"
    );
    assert!(
        result.contains("pub async fn update_user"),
        "updateUser resolver missing"
    );
    assert!(
        result.contains("Err(async_graphql::Error::new(\"not implemented: mutation `createUser`\"))"),
        "mutation resolvers should use explicit error stubs instead of todo!()"
    );
    assert!(
        !result.contains("todo!("),
        "Rust GraphQL stubs should not panic with todo!()"
    );

    Ok(())
}

#[test]
fn test_rust_unimplemented_resolvers_answer_with_a_graphql_error() -> Result<()> {
    let schema = r#"
        type Query { hello: String! }
        type Mutation { greet(name: String!): String! }
        type Subscription { events: String! }
    "#;
    let queries = r##"
#[cfg(test)]
mod stubs {
    use super::*;
    use futures_util::StreamExt;

    #[tokio::test]
    async fn every_stub_is_an_error() {
        let schema = build_schema();
        for (query, message) in [
            ("{ hello }", "not implemented: query `hello`"),
            (r#"mutation { greet(name: "Ada") }"#, "not implemented: mutation `greet`"),
        ] {
            let response = schema.execute(query).await;
            assert_eq!(response.errors.len(), 1, "{response:?}");
            assert_eq!(response.errors[0].message, message);
        }
        let responses: Vec<_> = schema.execute_stream("subscription { events }").collect().await;
        assert_eq!(responses.len(), 1, "{responses:?}");
        assert_eq!(responses[0].errors[0].message, "not implemented: subscription `events`");
    }
}
"##;

    let code = generate_rust_graphql(schema, "all")? + queries;
    let _guard = RUST_CARGO_VALIDATION_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    QualityValidator::new(TargetLanguage::Rust).run_rust_tests(&code)?;

    Ok(())
}

#[test]
fn test_rust_generate_schema_definition() -> Result<()> {
    let schema = r#"
        type Query { hello: String! }
        type Mutation { greet(name: String!): String! }
    "#;

    let result = generate_rust_graphql(schema, "schema")?;

    assert!(
        result.contains("pub fn build_schema()"),
        "build_schema function missing"
    );
    assert!(result.contains("Schema::build"), "Schema builder missing");
    assert!(result.contains("Query::default()"), "Query initialization missing");
    assert!(
        result.contains("Mutation::default()"),
        "Mutation initialization missing"
    );
    assert!(result.contains("#[tokio::test]"), "test module missing");

    Ok(())
}

#[test]
fn test_rust_generate_complete_output() -> Result<()> {
    let schema = r#"
        type Query {
            user(id: ID!): User
        }
        type User {
            id: ID!
            name: String!
        }
    "#;

    let result = generate_rust_graphql(schema, "all")?;

    assert!(result.contains("pub struct User"), "User type missing");
    assert!(result.contains("async_graphql::SimpleObject"), "SimpleObject missing");

    assert!(result.contains("pub struct Query"), "Query resolver missing");
    assert!(result.contains("pub async fn user"), "user resolver missing");

    assert!(result.contains("pub fn build_schema()"), "build_schema missing");

    Ok(())
}

#[test]
fn test_rust_nullable_list_handling() -> Result<()> {
    let schema = r#"
        type Query {
            required: [String!]!
            nullable: [String!]
            listOfNullable: [String]!
            allNullable: [String]
        }
    "#;

    let result = generate_rust_graphql(schema, "resolvers")?;

    assert!(result.contains("Vec<"), "list type handling missing");
    assert!(result.contains("Option<"), "nullable type handling missing");
    assert!(result.contains("pub async fn"), "resolver functions missing");

    Ok(())
}

#[test]
fn test_rust_custom_scalar_support() -> Result<()> {
    let schema = r#"
        scalar DateTime
        scalar JSON
        type Query {
            createdAt: DateTime!
            metadata: JSON
        }
    "#;

    let result = generate_rust_graphql(schema, "types")?;

    assert!(result.contains("DateTime"), "DateTime scalar not handled");
    assert!(result.contains("JSON"), "JSON scalar not handled");

    Ok(())
}

#[test]
fn test_rust_field_with_multiple_arguments() -> Result<()> {
    let schema = r#"
        type Query {
            users(limit: Int, offset: Int, status: String): [User!]!
        }
        type User {
            id: ID!
            name: String!
        }
    "#;

    let result = generate_rust_graphql(schema, "resolvers")?;

    assert!(result.contains("pub async fn users"), "users resolver missing");
    assert!(result.contains("limit: Option<i32>"), "limit parameter missing");
    assert!(result.contains("offset: Option<i32>"), "offset parameter missing");
    assert!(result.contains("status: Option<String>"), "status parameter missing");

    Ok(())
}

#[test]
fn test_recursive_type_definition() -> Result<()> {
    let schema = r#"
        type Query { tree: TreeNode }
        type TreeNode {
            value: String!
            children: [TreeNode!]!
        }
    "#;

    let result = generate_rust_graphql(schema, "types")?;

    assert!(result.contains("pub struct TreeNode"), "TreeNode not generated");
    assert!(result.contains("TreeNode"), "recursive type reference missing");
    assert!(result.contains("children"), "children field missing");

    Ok(())
}

#[test]
fn test_nested_input_objects() -> Result<()> {
    let schema = r#"
        input Address {
            street: String!
            city: String!
        }
        input CreateUserInput {
            name: String!
            address: Address!
        }
        type Query { dummy: String }
    "#;

    let result = generate_rust_graphql(schema, "types")?;

    assert!(result.contains("pub struct Address"), "Address input not generated");
    assert!(
        result.contains("pub struct CreateUserInput"),
        "CreateUserInput not generated"
    );
    assert!(result.contains("pub address: Address"), "nested input field missing");

    Ok(())
}

#[test]
fn test_empty_schema_handling() -> Result<()> {
    let schema = r#"
        type Query {
            dummy: String
        }
    "#;

    let result = generate_rust_graphql(schema, "types")?;
    assert!(
        result.contains("// GraphQL type definitions"),
        "minimal types should still emit module header"
    );

    Ok(())
}

#[test]
fn test_schema_with_descriptions() -> Result<()> {
    let schema = r#"
        """User type with complete profile information"""
        type User {
            """Unique identifier"""
            id: ID!
            """User display name"""
            name: String!
        }
        type Query {
            """Fetch user by ID"""
            user(id: ID!): User
        }
    "#;

    let result = generate_rust_graphql(schema, "types")?;

    assert!(
        result.contains("pub struct User"),
        "User with descriptions not generated"
    );
    assert!(result.contains("id"), "id field reference missing");
    assert!(result.contains("name"), "name field reference missing");

    Ok(())
}

#[test]
fn test_schema_with_deprecated_fields() -> Result<()> {
    let schema = r#"
        type Query {
            oldField: String @deprecated(reason: "Use newField instead")
            newField: String!
        }
    "#;

    let result = generate_rust_graphql(schema, "resolvers")?;

    assert!(
        result.contains("pub async fn old_field"),
        "deprecated field still generated"
    );
    assert!(result.contains("pub async fn new_field"), "new field missing");

    Ok(())
}

#[test]
fn test_invalid_graphql_sdl_returns_error() {
    let invalid_schema = r#"
        type Query {
            hello String!  // missing colon
        }
    "#;

    let result = generate_rust_graphql(invalid_schema, "types");
    assert!(result.is_err(), "should reject invalid SDL");
}

#[test]
fn test_parse_simple_schema() -> Result<()> {
    let sdl = r#"
        type Query {
            hello: String!
        }
    "#;

    let schema = parse_graphql_sdl_string(sdl)?;

    assert!(!schema.queries.is_empty(), "queries not parsed");
    assert_eq!(schema.queries[0].name, "hello", "query name incorrect");
    assert_eq!(
        schema.queries[0].type_name, "String",
        "query type should contain bare type name only"
    );
    assert!(!schema.queries[0].is_nullable, "String! should not be nullable");

    Ok(())
}

#[test]
fn test_parse_schema_with_multiple_types() -> Result<()> {
    let sdl = r#"
        type Query {
            users: [User!]!
        }
        type User {
            id: ID!
            name: String!
        }
        type Post {
            id: ID!
            title: String!
            author: User!
        }
    "#;

    let schema = parse_graphql_sdl_string(sdl)?;

    assert!(schema.types.contains_key("User"), "User type not parsed");
    assert!(schema.types.contains_key("Post"), "Post type not parsed");

    let user = &schema.types["User"];
    assert_eq!(user.kind, TypeKind::Object, "User should be Object kind");
    assert_eq!(user.fields.len(), 2, "User should have 2 fields");

    Ok(())
}

#[test]
fn test_parse_schema_with_all_type_kinds() -> Result<()> {
    let sdl = r#"
        type Query { dummy: String }

        type User {
            id: ID!
            name: String!
        }

        interface Node {
            id: ID!
        }

        enum Status {
            ACTIVE
            INACTIVE
        }

        input UserInput {
            name: String!
        }

        union SearchResult = User | Post

        type Post {
            id: ID!
            title: String!
        }

        scalar DateTime
    "#;

    let schema = parse_graphql_sdl_string(sdl)?;

    assert!(schema.types.contains_key("User"), "Object type not parsed");
    assert!(schema.types.contains_key("Node"), "Interface type not parsed");
    assert!(schema.types.contains_key("Status"), "Enum type not parsed");
    assert!(schema.types.contains_key("UserInput"), "InputObject type not parsed");
    assert!(schema.types.contains_key("SearchResult"), "Union type not parsed");
    assert!(schema.types.contains_key("DateTime"), "Scalar type not parsed");

    assert_eq!(schema.types["Node"].kind, TypeKind::Interface);
    assert_eq!(schema.types["Status"].kind, TypeKind::Enum);
    assert_eq!(schema.types["UserInput"].kind, TypeKind::InputObject);
    assert_eq!(schema.types["SearchResult"].kind, TypeKind::Union);
    assert_eq!(schema.types["DateTime"].kind, TypeKind::Scalar);

    Ok(())
}

#[test]
fn test_python_generate_msgspec_struct() -> Result<()> {
    let schema = r#"
        type User {
            id: ID!
            name: String!
            email: String
        }
        type Query { user: User }
    "#;

    let result = generate_python_graphql(schema, "types")?;

    assert!(
        result.contains("class User(Struct, frozen=True, kw_only=True):"),
        "msgspec Struct with frozen and kw_only not generated"
    );
    assert!(result.contains("id: str"), "id field not generated");
    assert!(result.contains("name: str"), "name field not generated");
    assert!(
        result.contains("email: str | None"),
        "nullable email field not generated"
    );
    assert!(result.contains("from msgspec import Struct"), "msgspec import missing");

    Ok(())
}

#[test]
fn test_python_generate_enum() -> Result<()> {
    let schema = r#"
        enum Status {
            ACTIVE
            INACTIVE
            PENDING
        }
        type Query { status: Status! }
    "#;

    let result = generate_python_graphql(schema, "types")?;

    assert!(result.contains("class Status(str, Enum):"), "Status enum not generated");
    assert!(result.contains("ACTIVE = \"ACTIVE\""), "ACTIVE variant missing");
    assert!(result.contains("INACTIVE = \"INACTIVE\""), "INACTIVE variant missing");
    assert!(result.contains("PENDING = \"PENDING\""), "PENDING variant missing");
    assert!(result.contains("from enum import Enum"), "enum import missing");

    Ok(())
}

#[test]
fn test_python_generate_input_struct() -> Result<()> {
    let schema = r#"
        input CreateUserInput {
            name: String!
            email: String!
            age: Int
        }
        type Query { dummy: String }
    "#;

    let result = generate_python_graphql(schema, "types")?;

    assert!(
        result.contains("class CreateUserInput(Struct, frozen=True, kw_only=True):"),
        "CreateUserInput Struct not generated"
    );
    assert!(result.contains("name: str"), "name field missing");
    assert!(result.contains("email: str"), "email field missing");
    assert!(result.contains("age: int | None"), "nullable age field incorrect");

    Ok(())
}

#[test]
fn test_python_generate_union_type() -> Result<()> {
    let schema = r#"
        type User { id: ID! name: String! }
        type Post { id: ID! title: String! }
        union SearchResult = User | Post
        type Query { search: SearchResult }
    "#;

    let result = generate_python_graphql(schema, "types")?;

    assert!(
        result.contains("SearchResult: TypeAlias = \"User | Post\""),
        "SearchResult union not generated"
    );
    assert!(
        !result.contains("| Any"),
        "SearchResult should not include | Any for pyrefly compliance"
    );

    Ok(())
}

#[test]
fn test_python_nullable_field() -> Result<()> {
    let schema = r#"
        type User {
            id: ID!
            email: String
        }
        type Query { user: User }
    "#;

    let result = generate_python_graphql(schema, "types")?;

    assert!(
        result.contains("email: str | None"),
        "nullable field should use | None syntax"
    );
    assert!(!result.contains("Optional[str]"), "should use | None, not Optional");

    Ok(())
}

#[test]
fn test_python_non_null_field() -> Result<()> {
    let schema = r#"
        type User {
            id: ID!
            name: String!
        }
        type Query { user: User }
    "#;

    let result = generate_python_graphql(schema, "types")?;

    assert!(
        result.contains("name: str"),
        "non-null string field should be plain str"
    );
    assert!(
        !result.contains("name: str | None"),
        "non-null field should not have | None"
    );

    Ok(())
}

#[test]
fn test_python_list_field() -> Result<()> {
    let schema = r#"
        type Post { id: ID! title: String! }
        type User {
            id: ID!
            posts: [Post!]!
        }
        type Query { user: User }
    "#;

    let result = generate_python_graphql(schema, "types")?;

    assert!(
        result.contains("posts: list[Post]"),
        "list field not generated correctly"
    );
    assert!(!result.contains("List[Post]"), "should use list[...], not List[...]");

    Ok(())
}

#[test]
fn test_python_nullable_list_elements() -> Result<()> {
    let schema = r#"
        type Comment { id: ID! text: String! }
        type Post {
            id: ID!
            comments: [Comment]!
        }
        type Query { post: Post }
    "#;

    let result = generate_python_graphql(schema, "types")?;

    assert!(
        result.contains("comments: list[Comment | None]"),
        "list with nullable elements not generated correctly"
    );

    Ok(())
}

#[test]
fn test_python_async_resolver() -> Result<()> {
    let schema = r#"
        type User { id: ID! name: String! }
        type Query { user(id: ID!): User }
    "#;

    let result = generate_python_graphql(schema, "resolvers")?;

    assert!(
        result.contains("async def resolve_user"),
        "async resolver not generated"
    );
    assert!(result.contains("id: str"), "resolver parameter type hint missing");

    Ok(())
}

#[test]
fn test_python_resolver_type_hints() -> Result<()> {
    let schema = r#"
        type Query {
            hello: String!
            count: Int!
            flag: Boolean!
        }
    "#;

    let result = generate_python_graphql(schema, "resolvers")?;

    assert!(result.contains("-> str"), "String return type hint missing");
    assert!(result.contains("-> int"), "Int return type hint missing");
    assert!(result.contains("-> bool"), "Boolean return type hint missing");

    Ok(())
}

#[test]
fn test_python_custom_scalar() -> Result<()> {
    let schema = r#"
        scalar DateTime
        type Post {
            id: ID!
            createdAt: DateTime!
        }
        type Query { post: Post }
    "#;

    let result = generate_python_graphql(schema, "types")?;

    assert!(result.contains("createdAt: str"), "custom scalar should map to str");

    Ok(())
}

#[test]
fn test_python_deprecated_field() -> Result<()> {
    let schema = r#"
        type User {
            id: ID!
            name: String! @deprecated(reason: "Use fullName instead")
            fullName: String
        }
        type Query { user: User }
    "#;

    let result = generate_python_graphql(schema, "schema")?;

    assert!(
        result.contains("@deprecated"),
        "deprecation directive not preserved in schema"
    );
    assert!(
        result.contains("Use fullName instead"),
        "deprecation reason not preserved"
    );

    Ok(())
}

#[test]
fn test_python_docstring() -> Result<()> {
    let schema = r#"
        """User account type"""
        type User {
            """User unique identifier"""
            id: ID!
            """User full name"""
            name: String!
        }
        type Query { user: User }
    "#;

    let result = generate_python_graphql(schema, "types")?;

    assert!(
        result.contains("\"\"\"User account type\"\"\""),
        "class docstring missing"
    );
    assert!(
        result.contains("# User unique identifier"),
        "field description comment missing"
    );
    assert!(result.contains("# User full name"), "field description comment missing");

    Ok(())
}

#[test]
fn test_python_complete_schema() -> Result<()> {
    let schema = r#"
        type Query { hello: String! }
        type Mutation { greet(name: String!): String! }
    "#;

    let result = generate_python_graphql(schema, "schema")?;

    assert!(
        result.contains("from ariadne import make_executable_schema, QueryType, MutationType"),
        "Ariadne imports missing"
    );
    assert!(
        result.contains("def _register_query_resolvers() -> None:"),
        "query resolver registration helper missing"
    );
    assert!(result.contains("type_defs = \"\"\""), "SDL string not embedded");
    assert!(result.contains("query = QueryType()"), "Query type not created");
    assert!(
        result.contains("mutation = MutationType()"),
        "Mutation type not created"
    );
    assert!(
        result.contains("schema = make_executable_schema(type_defs, query, mutation)"),
        "executable schema not created"
    );
    assert!(
        result.contains("__all__ = [\"schema\", \"type_defs\"]"),
        "exports not defined"
    );

    Ok(())
}

#[test]
fn test_python_mutation_resolver() -> Result<()> {
    let schema = r#"
        type Mutation {
            createUser(name: String!, email: String!): String!
        }
        type Query { dummy: String }
    "#;

    let result = generate_python_graphql(schema, "resolvers")?;

    assert!(
        result.contains("async def resolve_create_user"),
        "mutation resolver not generated"
    );
    assert!(result.contains("name: str"), "mutation parameter type hint missing");
    assert!(result.contains("email: str"), "mutation parameter type hint missing");
    assert!(result.contains("-> str"), "mutation return type hint missing");

    Ok(())
}

#[test]
fn test_python_generated_graphql_validates() -> Result<()> {
    let schema = r#"
        type Query {
            hello: String!
            user(id: ID!): User
        }

        type Mutation {
            createUser(name: String!): User!
        }

        type Subscription {
            userCreated: User!
        }

        type User {
            id: ID!
            name: String!
        }
    "#;

    let result = generate_python_graphql(schema, "all")?;
    assert!(
        result.contains("async def subscribe_user_created"),
        "subscription source stub missing from combined Python output"
    );
    assert!(
        result.contains("async def resolve_user_created"),
        "subscription resolver stub missing from combined Python output"
    );
    let report = QualityValidator::new(TargetLanguage::Python)
        .validate_all(&result)
        .expect("Python GraphQL validation should run");

    assert!(
        report.is_valid(),
        "Python GraphQL output should validate cleanly: {report}"
    );

    Ok(())
}

#[test]
fn test_typescript_generate_basic_output() -> Result<()> {
    let schema = r#"
        type Query { hello: String! }
        type User { id: ID! name: String! }
    "#;

    let result = generate_typescript_graphql(schema, "types")?;

    assert!(result.contains("/**"), "TypeScript JSDoc missing");
    assert!(result.contains("// GraphQL Types"), "TypeScript comment missing");

    Ok(())
}

#[test]
fn test_typescript_resolvers_output() -> Result<()> {
    let schema = r#"
        type Query { user(id: ID!): User }
        type User { id: ID! name: String! }
    "#;

    let result = generate_typescript_graphql(schema, "resolvers")?;

    assert!(result.contains("// GraphQL Resolvers"), "resolver section missing");
    assert!(
        result.contains("export const queryResolvers"),
        "Query resolvers missing"
    );

    Ok(())
}

#[test]
fn test_typescript_generate_interface_from_object() -> Result<()> {
    let schema = r#"
        type User {
            id: ID!
            name: String!
            email: String
        }
        type Query { dummy: String }
    "#;

    let result = generate_typescript_graphql(schema, "types")?;

    assert!(result.contains("export interface User"), "User interface not generated");
    assert!(result.contains("id: string"), "id field not generated");
    assert!(result.contains("name: string"), "name field not generated");
    assert!(
        result.contains("email: string | null"),
        "nullable email field not generated"
    );

    Ok(())
}

#[test]
fn test_typescript_generate_enum() -> Result<()> {
    let schema = r#"
        enum Status {
            ACTIVE
            INACTIVE
            PENDING
        }
        type Query { dummy: String }
    "#;

    let result = generate_typescript_graphql(schema, "types")?;

    assert!(result.contains("export enum Status"), "Status enum not generated");
    assert!(result.contains("ACTIVE"), "ACTIVE variant missing");
    assert!(result.contains("INACTIVE"), "INACTIVE variant missing");
    assert!(result.contains("PENDING"), "PENDING variant missing");

    Ok(())
}

#[test]
fn test_typescript_generate_input_type() -> Result<()> {
    let schema = r#"
        input CreateUserInput {
            name: String!
            email: String!
            age: Int
        }
        type Query { dummy: String }
    "#;

    let result = generate_typescript_graphql(schema, "types")?;

    assert!(
        result.contains("export interface CreateUserInput"),
        "CreateUserInput not generated"
    );
    assert!(result.contains("name: string"), "name field missing");
    assert!(result.contains("email: string"), "email field missing");
    assert!(result.contains("age: number | null"), "nullable age field incorrect");

    Ok(())
}

#[test]
fn test_typescript_generate_union_type() -> Result<()> {
    let schema = r#"
        type User { id: ID! name: String! }
        type Post { id: ID! title: String! }
        union SearchResult = User | Post
        type Query { search: SearchResult }
    "#;

    let result = generate_typescript_graphql(schema, "types")?;

    assert!(
        result.contains("export type SearchResult"),
        "SearchResult union not generated"
    );
    assert!(result.contains("User | Post"), "union members not generated");

    Ok(())
}

#[test]
fn test_typescript_nullable_field() -> Result<()> {
    let schema = r#"
        type User {
            id: ID!
            email: String
        }
        type Query { user: User }
    "#;

    let result = generate_typescript_graphql(schema, "types")?;

    assert!(
        result.contains("email: string | null"),
        "nullable field should use | null syntax"
    );

    Ok(())
}

#[test]
fn test_typescript_non_null_field() -> Result<()> {
    let schema = r#"
        type User {
            id: ID!
            name: String!
        }
        type Query { user: User }
    "#;

    let result = generate_typescript_graphql(schema, "types")?;

    assert!(
        result.contains("name: string"),
        "non-null string field should be plain string"
    );
    assert!(
        !result.contains("name: string | null"),
        "non-null field should not have null union"
    );

    Ok(())
}

#[test]
fn test_typescript_list_field() -> Result<()> {
    let schema = r#"
        type Post { id: ID! title: String! }
        type User {
            id: ID!
            posts: [Post!]!
        }
        type Query { user: User }
    "#;

    let result = generate_typescript_graphql(schema, "types")?;

    assert!(result.contains("posts: Post[]"), "list field should use array syntax");

    Ok(())
}

#[test]
fn test_typescript_nullable_list_elements() -> Result<()> {
    let schema = r#"
        type Comment { id: ID! text: String! }
        type Post {
            id: ID!
            comments: [Comment]!
        }
        type Query { post: Post }
    "#;

    let result = generate_typescript_graphql(schema, "types")?;

    assert!(
        result.contains("comments: (Comment | null)[]"),
        "list with nullable elements should use union syntax"
    );

    Ok(())
}

#[test]
fn test_typescript_resolver_type_signature() -> Result<()> {
    let schema = r#"
        type User { id: ID! name: String! }
        type Query {
            user(id: ID!): User
            users: [User!]!
        }
    "#;

    let result = generate_typescript_graphql(schema, "resolvers")?;

    assert!(
        result.contains("export type QueryResolvers"),
        "QueryResolvers type missing"
    );
    assert!(result.contains("user:"), "user resolver field missing");
    assert!(result.contains("users:"), "users resolver field missing");

    Ok(())
}

#[test]
fn test_typescript_resolver_implementation() -> Result<()> {
    let schema = r#"
        type User { id: ID! name: String! }
        type Query { user(id: ID!): User }
    "#;

    let result = generate_typescript_graphql(schema, "resolvers")?;

    assert!(
        result.contains("export const queryResolvers"),
        "Query resolver implementation missing"
    );
    assert!(
        result.contains("async") || result.contains("Promise"),
        "resolver should support async"
    );

    Ok(())
}

#[test]
fn test_typescript_custom_scalar() -> Result<()> {
    let schema = r#"
        scalar DateTime
        type Post {
            id: ID!
            createdAt: DateTime!
        }
        type Query { post: Post }
    "#;

    let result = generate_typescript_graphql(schema, "types")?;

    assert!(result.contains("DateTime"), "custom scalar not handled");
    assert!(
        result.contains("createdAt: string"),
        "custom scalar should map to string"
    );

    Ok(())
}

#[test]
fn test_typescript_deprecated_field() -> Result<()> {
    let schema = r#"
        type Query {
            oldField: String @deprecated(reason: "Use newField instead")
            newField: String!
        }
    "#;

    let result = generate_typescript_graphql(schema, "types")?;

    assert!(result.contains("@deprecated"), "deprecated annotation missing");
    assert!(result.contains("newField: string"), "new field missing");

    Ok(())
}

#[test]
fn test_typescript_jsdoc_comments() -> Result<()> {
    let schema = r#"
        """User type with profile information"""
        type User {
            """Unique identifier"""
            id: ID!
            """User display name"""
            name: String!
        }
        type Query { user: User }
    "#;

    let result = generate_typescript_graphql(schema, "types")?;

    assert!(result.contains("/**"), "JSDoc comment missing");
    assert!(
        result.contains("User type with profile information") || result.contains("profile"),
        "type description missing"
    );

    Ok(())
}

#[test]
fn test_typescript_complete_schema() -> Result<()> {
    let schema = r#"
        type Query {
            hello: String!
        }
        type Mutation {
            greet(name: String!): String!
        }
    "#;

    let result = generate_typescript_graphql(schema, "all")?;

    assert!(result.contains("export interface Query"), "Query interface missing");
    assert!(
        result.contains("export interface Mutation"),
        "Mutation interface missing"
    );
    assert!(
        result.contains("export type QueryResolvers") || result.contains("Resolvers"),
        "resolver types missing"
    );

    Ok(())
}

#[test]
fn test_typescript_generated_graphql_validates() -> Result<()> {
    let schema = r#"
        type Query {
            hello: String!
        }

        type User {
            id: ID!
            name: String!
        }
    "#;

    let result = generate_typescript_graphql(schema, "all")?;
    let report = QualityValidator::new(TargetLanguage::TypeScript)
        .validate_all(&result)
        .expect("TypeScript GraphQL validation should run");

    assert!(
        report.is_valid(),
        "TypeScript GraphQL output should validate cleanly: {report}"
    );

    Ok(())
}

#[test]
fn test_typescript_mutation_resolver() -> Result<()> {
    let schema = r#"
        type User { id: ID! name: String! }
        type Query { dummy: String }
        type Mutation {
            createUser(name: String!): User!
            updateUser(id: ID!, name: String!): User
        }
    "#;

    let result = generate_typescript_graphql(schema, "resolvers")?;

    assert!(
        result.contains("export type MutationResolvers"),
        "MutationResolvers type missing"
    );
    assert!(
        result.contains("createUser") || result.contains("create"),
        "createUser resolver missing"
    );
    assert!(
        result.contains("updateUser") || result.contains("update"),
        "updateUser resolver missing"
    );

    Ok(())
}

#[test]
fn test_typescript_schema_definition_no_broken_imports() -> Result<()> {
    let schema = r#"
        type Query {
            hello: String!
            user(id: ID!): User
        }
        type User {
            id: ID!
            name: String!
            email: String
        }
        type Mutation {
            createUser(name: String!): User!
        }
    "#;

    let result = generate_typescript_graphql(schema, "schema")?;

    let imports_section = &result[..std::cmp::min(1000, result.len())];
    let has_broken_import = imports_section.lines().any(|line| {
        !line.trim_start().starts_with('*')
            && !line.trim_start().starts_with("//")
            && line.contains("import { resolvers } from './resolvers'")
    });

    assert!(
        !has_broken_import,
        "ERROR: TypeScript schema definition has broken import statement in code"
    );

    assert!(
        result.contains("import { makeExecutableSchema }"),
        "ERROR: Missing makeExecutableSchema import"
    );

    assert!(
        result.contains("Import your resolvers module") && result.contains("{ resolvers } from './resolvers'"),
        "ERROR: Missing resolver instructions"
    );

    assert!(result.contains("export { typeDefs }"), "ERROR: Missing typeDefs export");

    assert!(
        result.contains("const typeDefs") && result.contains("type Query"),
        "ERROR: Missing SDL in typeDefs"
    );

    assert!(
        result.contains("hello") && result.contains("user"),
        "ERROR: Query field names not documented"
    );

    assert!(
        result.contains("createUser"),
        "ERROR: Mutation field names not documented"
    );

    Ok(())
}

#[test]
fn test_ruby_generate_object_class() -> Result<()> {
    let schema = r#"
        type User {
            id: ID!
            name: String!
            email: String
        }
        type Query { user: User }
    "#;

    let result = generate_ruby_graphql(schema, "types")?;

    assert!(
        result.contains("class User < GraphQL::Schema::Object"),
        "User class not generated"
    );
    assert!(
        result.contains("field :id") && result.contains("null: false"),
        "id field missing"
    );
    assert!(
        result.contains("field :name") && result.contains("null: false"),
        "name field missing"
    );
    assert!(
        result.contains("field :email") && result.contains("null: true"),
        "nullable email field missing"
    );
    assert!(result.contains("module Types"), "Types module missing");

    Ok(())
}

#[test]
fn test_ruby_generate_enum_class() -> Result<()> {
    let schema = r#"
        enum Status {
            ACTIVE
            INACTIVE
            PENDING
        }
        type Query { status: Status! }
    "#;

    let result = generate_ruby_graphql(schema, "types")?;

    assert!(
        result.contains("class Status < GraphQL::Schema::Enum"),
        "Status enum class not generated"
    );
    assert!(
        result.contains("value :ACTIVE") || result.contains("ACTIVE"),
        "ACTIVE value missing"
    );
    assert!(
        result.contains("value :INACTIVE") || result.contains("INACTIVE"),
        "INACTIVE value missing"
    );
    assert!(
        result.contains("value :PENDING") || result.contains("PENDING"),
        "PENDING value missing"
    );

    Ok(())
}

#[test]
fn test_ruby_generate_input_class() -> Result<()> {
    let schema = r#"
        input CreateUserInput {
            name: String!
            email: String!
            age: Int
        }
        type Query { dummy: String }
    "#;

    let result = generate_ruby_graphql(schema, "types")?;

    assert!(
        result.contains("class CreateUserInput < GraphQL::Schema::InputObject"),
        "InputObject class not generated"
    );
    assert!(
        result.contains("argument :name") && (result.contains("required: true") || !result.contains("required: false")),
        "name argument missing"
    );
    assert!(
        result.contains("argument :email")
            && (result.contains("required: true") || !result.contains("required: false")),
        "email argument missing"
    );
    assert!(result.contains("argument :age"), "age argument missing");

    Ok(())
}

#[test]
fn test_ruby_generate_union_class() -> Result<()> {
    let schema = r#"
        type User { id: ID! }
        type Post { id: ID! }
        union SearchResult = User | Post
        type Query { search: SearchResult }
    "#;

    let result = generate_ruby_graphql(schema, "types")?;

    assert!(
        result.contains("class SearchResult < GraphQL::Schema::Union"),
        "Union class not generated"
    );
    assert!(
        result.contains("possible_type") && (result.contains("User") || result.contains("user")),
        "User possible type missing"
    );
    assert!(
        result.contains("possible_type") && (result.contains("Post") || result.contains("post")),
        "Post possible type missing"
    );

    Ok(())
}

#[test]
fn test_ruby_field_nullability() -> Result<()> {
    let schema = r#"
        type User {
            id: ID!
            name: String!
            bio: String
        }
        type Query { user: User }
    "#;

    let result = generate_ruby_graphql(schema, "types")?;

    assert!(
        result.contains("field :id") && result.contains("null: false"),
        "id should not be nullable"
    );
    assert!(
        result.contains("field :name") && result.contains("null: false"),
        "name should not be nullable"
    );
    assert!(
        result.contains("field :bio") && result.contains("null: true"),
        "bio should be nullable"
    );

    Ok(())
}

#[test]
fn test_ruby_field_types() -> Result<()> {
    let schema = r#"
        type User {
            id: ID!
            name: String!
            age: Int
            score: Float
            active: Boolean
        }
        type Query { user: User }
    "#;

    let result = generate_ruby_graphql(schema, "types")?;

    assert!(
        result.contains("field :id") && result.contains("ID"),
        "ID type mapping missing"
    );
    assert!(
        result.contains("field :name") && result.contains("String"),
        "String type mapping missing"
    );
    assert!(
        result.contains("field :age") && result.contains("Integer"),
        "Int type mapping missing"
    );
    assert!(
        result.contains("field :score") && result.contains("Float"),
        "Float type mapping missing"
    );
    assert!(
        result.contains("field :active") && result.contains("Boolean"),
        "Boolean type mapping missing"
    );

    Ok(())
}

#[test]
fn test_ruby_list_fields() -> Result<()> {
    let schema = r#"
        type Post { id: ID! }
        type User {
            id: ID!
            posts: [Post!]!
        }
        type Query { user: User }
    "#;

    let result = generate_ruby_graphql(schema, "types")?;

    assert!(
        result.contains("field :posts") && (result.contains("Types::Post") || result.contains("post")),
        "list field syntax incorrect"
    );

    Ok(())
}

#[test]
fn test_ruby_resolver_method() -> Result<()> {
    let schema = r#"
        type User {
            id: ID!
            name: String!
        }
        type Query {
            user(id: ID!): User
            users: [User!]!
        }
    "#;

    let result = generate_ruby_graphql(schema, "resolvers")?;

    assert!(result.contains("class QueryType"), "QueryType class missing");
    assert!(
        result.contains("def user(id:") || result.contains("def user"),
        "user method with keyword argument missing"
    );
    assert!(result.contains("def users"), "users method missing");

    Ok(())
}

#[test]
fn test_ruby_deprecation_reason() -> Result<()> {
    let schema = r#"
        type Query {
            oldField: String @deprecated(reason: "Use newField instead")
            newField: String!
        }
    "#;

    let result = generate_ruby_graphql(schema, "resolvers")?;

    assert!(
        result.contains("def old_field") || result.contains("oldField"),
        "deprecated field method missing"
    );
    assert!(
        result.contains("def new_field") || result.contains("newField"),
        "new field method missing"
    );

    Ok(())
}

#[test]
fn test_ruby_custom_scalar() -> Result<()> {
    let schema = r#"
        scalar DateTime
        type Post {
            id: ID!
            createdAt: DateTime!
        }
        type Query { post: Post }
    "#;

    let result = generate_ruby_graphql(schema, "types")?;

    assert!(
        result.contains("field :createdAt") && result.contains("GraphQL::Types::ISO8601DateTime"),
        "custom scalar handling missing"
    );

    Ok(())
}

#[test]
fn test_ruby_complete_schema() -> Result<()> {
    let schema = r#"
        type Query {
            hello: String!
        }
        type Mutation {
            greet(name: String!): String!
        }
    "#;

    let result = generate_ruby_graphql(schema, "schema")?;

    assert!(
        result.contains("class AppSchema < GraphQL::Schema") || result.contains("class MySchema"),
        "Schema class missing"
    );
    assert!(
        result.contains("query QueryType") || result.contains("QueryType"),
        "query type declaration missing"
    );
    assert!(
        result.contains("mutation MutationType") || result.contains("MutationType"),
        "mutation type declaration missing"
    );

    Ok(())
}

#[test]
fn test_ruby_mutation_resolver() -> Result<()> {
    let schema = r#"
        type User { id: ID! name: String! }
        type Query { dummy: String }
        type Mutation {
            createUser(name: String!): User!
            updateUser(id: ID!, name: String!): User
        }
    "#;

    let result = generate_ruby_graphql(schema, "resolvers")?;

    assert!(result.contains("class MutationType"), "MutationType class missing");
    assert!(
        result.contains("def create_user") || result.contains("def createUser"),
        "createUser resolver missing"
    );
    assert!(
        result.contains("def update_user") || result.contains("def updateUser"),
        "updateUser resolver missing"
    );

    Ok(())
}

#[test]
fn test_ruby_generated_graphql_validates() -> Result<()> {
    let schema = r#"
        input UserFilter {
            active: Boolean
            tags: [String!]
        }

        type User {
            id: ID!
            name: String!
            active: Boolean!
        }

        type Query {
            user(id: ID!): User
            users(filter: UserFilter): [User!]!
        }
    "#;

    let result = generate_ruby_graphql(schema, "all")?;
    let report = QualityValidator::new(TargetLanguage::Ruby)
        .validate_all(&result)
        .expect("ruby graphql validation should run");

    assert!(
        report.is_valid(),
        "generated Ruby GraphQL code should validate cleanly: {report}"
    );

    Ok(())
}

#[test]
fn test_php_generate_object_class() -> Result<()> {
    let schema = r#"
        type Query { dummy: String }
        type User {
            id: ID!
            name: String!
            email: String
        }
    "#;

    let result = generate_php_graphql(schema, "types")?;

    assert!(result.contains("<?php"), "PHP opening tag missing");
    assert!(result.contains("declare(strict_types=1)"), "PHP strict types missing");
    assert!(result.contains("class User"), "User class missing");
    assert!(result.contains("public"), "public visibility missing");
    assert!(result.contains("id"), "id field missing");
    assert!(result.contains("name"), "name field missing");
    assert!(result.contains("email"), "email field missing");

    Ok(())
}

#[test]
fn test_php_generate_enum() -> Result<()> {
    let schema = r#"
        enum UserStatus {
            ACTIVE
            INACTIVE
            PENDING
        }
        type Query { status: UserStatus! }
    "#;

    let result = generate_php_graphql(schema, "types")?;

    assert!(
        result.contains(r"final class UserStatusType extends \GraphQL\Type\Definition\EnumType"),
        "GraphQL enum type class missing"
    );
    assert!(result.contains("'name' => 'UserStatus'"), "enum type name missing");
    assert!(result.contains("ACTIVE"), "ACTIVE case missing");
    assert!(result.contains("INACTIVE"), "INACTIVE case missing");
    assert!(result.contains("PENDING"), "PENDING case missing");

    Ok(())
}

#[test]
fn test_php_generate_input_class() -> Result<()> {
    let schema = r#"
        input CreateUserInput {
            name: String!
            email: String!
            age: Int
        }
        type Query { dummy: String }
    "#;

    let result = generate_php_graphql(schema, "types")?;

    assert!(result.contains("class CreateUserInput"), "input class missing");
    assert!(result.contains("name"), "name field missing");
    assert!(result.contains("email"), "email field missing");
    assert!(result.contains("age"), "age field missing");

    Ok(())
}

#[test]
fn test_php_generate_union_class() -> Result<()> {
    let schema = r#"
        type User { id: ID! name: String! }
        type Post { id: ID! title: String! }
        union SearchResult = User | Post
        type Query { search: SearchResult }
    "#;

    let result = generate_php_graphql(schema, "types")?;

    assert!(result.contains("SearchResult"), "union type missing");
    assert!(
        result.contains("User") || result.contains("Post"),
        "union members missing"
    );

    Ok(())
}

#[test]
fn test_php_strict_types() -> Result<()> {
    let schema = r#"
        type Query { hello: String! }
    "#;

    let result = generate_php_graphql(schema, "types")?;

    let lines: Vec<&str> = result.lines().collect();
    let has_opening_tag = lines.iter().any(|l| l.contains("<?php"));
    let has_strict = lines.iter().any(|l| l.contains("declare(strict_types=1)"));

    assert!(has_opening_tag, "PHP opening tag missing");
    assert!(has_strict, "strict_types declaration missing");

    Ok(())
}

#[test]
fn test_php_namespace() -> Result<()> {
    let schema = r#"
        type Query { hello: String! }
    "#;

    let result = generate_php_graphql(schema, "types")?;

    assert!(result.contains("namespace"), "PSR-4 namespace missing");
    assert!(result.contains("GraphQL"), "GraphQL namespace missing");

    Ok(())
}

#[test]
fn test_php_field_types() -> Result<()> {
    let schema = r#"
        type Query { dummy: String }
        type User {
            id: ID!
            name: String!
            email: String
            age: Int
        }
    "#;

    let result = generate_php_graphql(schema, "types")?;

    assert!(
        result.contains("string") || result.contains("?string"),
        "string type missing"
    );
    assert!(result.contains("int") || result.contains("?int"), "int type missing");

    Ok(())
}

#[test]
fn test_php_list_fields() -> Result<()> {
    let schema = r#"
        type Query { dummy: String }
        type User {
            id: ID!
            tags: [String!]!
        }
    "#;

    let result = generate_php_graphql(schema, "types")?;

    assert!(result.contains("User"), "User class missing");
    assert!(result.contains("tags"), "tags field missing");

    Ok(())
}

#[test]
fn test_php_resolver_signatures() -> Result<()> {
    let schema = r#"
        type Query {
            user(id: ID!): User
        }
        type User {
            id: ID!
            name: String!
        }
    "#;

    let result = generate_php_graphql(schema, "resolvers")?;

    assert!(
        result.contains("function") || result.contains("public"),
        "resolver method missing"
    );

    Ok(())
}

#[test]
fn test_php_custom_scalar() -> Result<()> {
    let schema = r#"
        scalar DateTime
        type Query { createdAt: DateTime! }
    "#;

    let result = generate_php_graphql(schema, "types")?;

    assert!(result.contains("DateTime"), "custom scalar not handled");

    Ok(())
}

#[test]
fn test_php_complete_schema() -> Result<()> {
    let schema = r#"
        type Query { hello: String! }
        type Mutation { greet(name: String!): String! }
    "#;

    let result = generate_php_graphql(schema, "all")?;

    assert!(result.contains("<?php"), "PHP opening tag missing");
    assert!(result.contains("declare(strict_types=1)"), "strict types missing");
    assert!(result.contains("namespace"), "namespace missing");

    Ok(())
}

#[test]
fn test_php_generated_graphql_validates() -> Result<()> {
    let schema = r#"
        input UserFilter {
            active: Boolean
            tags: [String!]
        }

        type User {
            id: ID!
            name: String!
            active: Boolean!
        }

        type Query {
            user(id: ID!): User
            users(filter: UserFilter): [User!]!
        }
    "#;

    let result = generate_php_graphql(schema, "all")?;
    let report = QualityValidator::new(TargetLanguage::Php)
        .validate_all(&result)
        .expect("php graphql validation should run");

    assert!(
        report.is_valid(),
        "generated PHP GraphQL code should validate cleanly: {report}"
    );

    Ok(())
}

#[test]
fn test_elixir_generated_graphql_uses_spikard_router() -> Result<()> {
    let schema = r#"
        type Query {
            user(id: ID!): User
        }

        type User {
            id: ID!
            name: String!
            email: String
        }
    "#;

    let result = generate_elixir_graphql(schema, "all")?;

    assert!(result.contains("use Spikard.Router"), "router macro missing");
    assert!(
        result.contains("post(\"/graphql\", &__MODULE__.handle_graphql/1)"),
        "graphql route missing"
    );
    assert!(
        result.contains("defmodule GeneratedGraphQL.Types.User"),
        "typed object module missing"
    );
    assert!(
        result.contains("@type query_user_args"),
        "resolver argument types missing"
    );

    Ok(())
}

#[test]
fn test_elixir_generated_graphql_with_subscription_validates() -> Result<()> {
    let schema = r#"
        type Query {
            health: String!
        }

        type Event {
            id: ID!
            message: String!
        }

        type Subscription {
            events: Event!
        }
    "#;

    let result = generate_elixir_graphql(schema, "all")?;

    assert!(
        result.contains("defmodule GeneratedGraphQL.Resolvers.Subscription"),
        "subscription resolver module missing"
    );

    let report = QualityValidator::new(TargetLanguage::Elixir)
        .validate_all(&result)
        .expect("Elixir GraphQL validation should run");

    assert!(
        report.is_valid(),
        "generated Elixir GraphQL code should validate cleanly: {report}"
    );

    Ok(())
}

#[test]
fn test_elixir_generated_graphql_with_nested_input_types_validates() -> Result<()> {
    let schema = r#"
        interface Node {
            id: ID!
        }

        enum Status {
            ACTIVE
            INACTIVE
        }

        input UserFilter {
            search: String
            limit: Int
        }

        type User implements Node {
            id: ID!
            name: String!
            status: Status!
        }

        type Query {
            hello: String!
            user(id: ID!): User
            users(filter: UserFilter): [User!]!
        }

        type Mutation {
            createUser(name: String!, status: Status!): User!
        }

        type Subscription {
            userCreated: User!
        }
    "#;

    let result = generate_elixir_graphql(schema, "all")?;
    let report = QualityValidator::new(TargetLanguage::Elixir)
        .validate_all(&result)
        .expect("Elixir GraphQL nested input validation should run");

    assert!(
        report.is_valid(),
        "generated Elixir GraphQL code with nested input types should validate cleanly: {report}"
    );

    Ok(())
}

#[test]
fn test_php_mutation_resolver() -> Result<()> {
    let schema = r#"
        type User { id: ID! name: String! }
        type Query { dummy: String }
        type Mutation {
            createUser(name: String!): User!
            updateUser(id: ID!, name: String!): User
        }
    "#;

    let result = generate_php_graphql(schema, "resolvers")?;

    assert!(
        result.contains("createUser") || result.contains("create"),
        "createUser resolver missing"
    );
    assert!(
        result.contains("updateUser") || result.contains("update"),
        "updateUser resolver missing"
    );

    Ok(())
}

#[test]
fn test_python_snake_case_conversion() -> Result<()> {
    let schema = r#"
        type User {
            id: ID!
            firstName: String!
            HTTPServerURL: String
            getFullName: String
        }
        type Query { user: User }
    "#;

    let result = generate_python_graphql(schema, "resolvers")?;

    assert!(result.contains("async def resolve_user"), "User resolver missing");
    assert!(result.contains("def resolve"), "resolver functions missing");

    Ok(())
}

#[test]
fn test_python_special_field_names() -> Result<()> {
    let schema = r#"
        type Query {
            _internalId: String!
            __typename: String!
            type: String
        }
    "#;

    let result = generate_python_graphql(schema, "resolvers")?;

    assert!(result.contains("async def resolve"), "resolver generation failed");

    Ok(())
}

#[test]
fn test_python_deeply_nested_lists() -> Result<()> {
    let schema = r#"
        type Tag { name: String! }
        type Post {
            id: ID!
            tags: [Tag!]!
        }
        type User {
            id: ID!
            posts: [Post!]!
        }
        type Query { users: [User!]! }
    "#;

    let result = generate_python_graphql(schema, "types")?;

    assert!(result.contains("class User"), "User type missing");
    assert!(result.contains("class Post"), "Post type missing");
    assert!(result.contains("class Tag"), "Tag type missing");
    assert!(result.contains("list[Post]"), "Post list type missing");
    assert!(result.contains("list[Tag]"), "Tag list type missing");

    Ok(())
}

#[test]
fn test_python_complex_argument_types() -> Result<()> {
    let schema = r#"
        input FilterInput {
            query: String!
            limit: Int
        }
        type Result { id: ID! }
        type Query {
            search(filter: FilterInput!, offset: Int): [Result!]!
        }
    "#;

    let result = generate_python_graphql(schema, "types")?;

    assert!(result.contains("class FilterInput"), "FilterInput class missing");
    assert!(result.contains("query: str"), "query field missing");
    assert!(result.contains("limit: int | None"), "nullable limit field missing");

    Ok(())
}

#[test]
fn test_python_enum_with_descriptions() -> Result<()> {
    let schema = r#"
        """User role enumeration"""
        enum UserRole {
            """Administrator with full access"""
            ADMIN
            """Regular user"""
            USER
            """Guest user with limited access"""
            GUEST
        }
        type Query { role: UserRole! }
    "#;

    let result = generate_python_graphql(schema, "types")?;

    assert!(result.contains("class UserRole(str, Enum)"), "UserRole enum missing");
    assert!(result.contains("ADMIN"), "ADMIN variant missing");
    assert!(result.contains("USER"), "USER variant missing");
    assert!(result.contains("GUEST"), "GUEST variant missing");

    Ok(())
}

#[test]
fn test_all_languages_parse_same_schema() -> Result<()> {
    let schema = r#"
        type Query {
            user(id: ID!): User
        }
        type User {
            id: ID!
            name: String!
            email: String
        }
    "#;

    let _rust = generate_rust_graphql(schema, "types")?;
    let _python = generate_python_graphql(schema, "types")?;
    let _typescript = generate_typescript_graphql(schema, "types")?;
    let _ruby = generate_ruby_graphql(schema, "types")?;
    let _php = generate_php_graphql(schema, "types")?;
    let _elixir = generate_elixir_graphql(schema, "types")?;

    Ok(())
}

#[test]
fn test_schema_parsing_consistency() -> Result<()> {
    let schema = r#"
        type Query {
            users(limit: Int, offset: Int): [User!]!
        }
        type User {
            id: ID!
            name: String!
            email: String
            createdAt: String!
        }
    "#;

    let parsed = parse_graphql_sdl_string(schema)?;

    assert!(!parsed.queries.is_empty(), "queries should be parsed");
    assert_eq!(parsed.queries.len(), 1, "should have 1 query");
    assert_eq!(parsed.queries[0].name, "users");
    assert_eq!(parsed.queries[0].arguments.len(), 2, "users should have 2 arguments");

    assert!(parsed.types.contains_key("User"), "User type should exist");
    let user = &parsed.types["User"];
    assert_eq!(user.fields.len(), 4, "User should have 4 fields");

    assert!(generate_rust_graphql(schema, "types").is_ok());
    assert!(generate_rust_graphql(schema, "resolvers").is_ok());
    assert!(generate_rust_graphql(schema, "schema").is_ok());
    assert!(generate_rust_graphql(schema, "all").is_ok());

    Ok(())
}

#[test]
fn test_complex_real_world_schema() -> Result<()> {
    let schema = r#"
        scalar DateTime

        enum UserRole {
            ADMIN
            MODERATOR
            USER
        }

        interface Node {
            id: ID!
            createdAt: DateTime!
        }

        type User implements Node {
            id: ID!
            createdAt: DateTime!
            name: String!
            email: String!
            role: UserRole!
            posts: [Post!]!
        }

        type Post implements Node {
            id: ID!
            createdAt: DateTime!
            title: String!
            content: String!
            author: User!
            comments: [Comment!]!
        }

        type Comment implements Node {
            id: ID!
            createdAt: DateTime!
            content: String!
            author: User!
            post: Post!
        }

        union SearchResult = User | Post | Comment

        input CreatePostInput {
            title: String!
            content: String!
        }

        input UpdatePostInput {
            title: String
            content: String
        }

        type Query {
            user(id: ID!): User
            users(limit: Int, offset: Int): [User!]!
            post(id: ID!): Post
            search(query: String!): [SearchResult!]!
        }

        type Mutation {
            createPost(input: CreatePostInput!): Post!
            updatePost(id: ID!, input: UpdatePostInput!): Post
            deletePost(id: ID!): Boolean!
        }
    "#;

    let parsed = parse_graphql_sdl_string(schema)?;

    assert!(parsed.types.contains_key("User"));
    assert!(parsed.types.contains_key("Post"));
    assert!(parsed.types.contains_key("Comment"));
    assert!(parsed.types.contains_key("UserRole"));
    assert!(parsed.types.contains_key("Node"));
    assert!(parsed.types.contains_key("SearchResult"));
    assert!(parsed.types.contains_key("CreatePostInput"));
    assert!(parsed.types.contains_key("UpdatePostInput"));

    assert!(generate_rust_graphql(schema, "types").is_ok());
    assert!(generate_rust_graphql(schema, "resolvers").is_ok());
    assert!(generate_rust_graphql(schema, "schema").is_ok());

    Ok(())
}

/// A schema whose text holds what ends or changes a string literal in the target languages.
const SCHEMA_WITH_SPECIAL_TEXT: &str = r##"
    """
    Ends with a "quote" and #{x} \d, \""" too
    SDL
    says "bye"
    """
    type User {
        name(prefix: String = "a\\b"): String @deprecated(reason: "back\\slash */ \"x\"")
    }
    type Query { user: User }
"##;

const SPECIAL_DESCRIPTION: &str = "Ends with a \"quote\" and #{x} \\d, \"\"\" too\nSDL\nsays \"bye\"";

fn assert_special_text_survives(sdl: &str) -> Result<()> {
    let parsed = parse_graphql_sdl_string(sdl)?;
    let user = &parsed.types["User"];
    assert_eq!(user.description.as_deref(), Some(SPECIAL_DESCRIPTION));
    assert_eq!(
        user.fields[0].deprecation_reason.as_deref(),
        Some("back\\slash */ \"x\"")
    );
    assert_eq!(user.fields[0].arguments[0].default_value.as_deref(), Some(r#""a\\b""#));
    Ok(())
}

/// The value of a literal whose only escapes are `\x53` and a backslash before the character itself.
fn unescape(literal: &str) -> String {
    let mut value = String::new();
    let mut characters = literal.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            value.push(character);
            continue;
        }
        match characters.next().expect("an escaped character") {
            'x' => {
                let code: String = characters.by_ref().take(2).collect();
                assert_eq!(code, "53");
                value.push('S');
            }
            escaped => value.push(escaped),
        }
    }
    value
}

#[test]
fn test_python_schema_embeds_descriptions_in_a_string() -> Result<()> {
    let result = generate_python_graphql(SCHEMA_WITH_SPECIAL_TEXT, "schema")?;

    let (_, rest) = result.split_once("type_defs = \"\"\"\n").expect("start of the SDL");
    let (literal, _) = rest.split_once("\"\"\"").expect("end of the SDL");
    assert!(literal.contains("type Query"), "the literal ends early:\n{result}");

    assert_special_text_survives(&unescape(literal))
}

#[test]
fn test_ruby_schema_embeds_the_sdl_without_ending_the_heredoc() -> Result<()> {
    let result = generate_ruby_graphql(SCHEMA_WITH_SPECIAL_TEXT, "schema")?;

    let (_, rest) = result.split_once("SCHEMA_SDL = <<~SDL\n").expect("start of the SDL");
    let (sdl, _) = rest.split_once("\nSDL\n").expect("end of the SDL");
    assert!(
        !sdl.lines().any(|line| line.trim() == "SDL"),
        "a description ends the heredoc:\n{result}"
    );
    assert!(
        !sdl.replace("\\#", "").contains("#{"),
        "the heredoc interpolates:\n{result}"
    );
    assert_special_text_survives(&unescape(sdl))
}

#[test]
fn test_typescript_deprecation_reason_stays_inside_its_comment() -> Result<()> {
    let result = generate_typescript_graphql(SCHEMA_WITH_SPECIAL_TEXT, "types")?;

    assert!(
        result.contains("/** @deprecated back\\slash *\\/ \"x\" */"),
        "reason not escaped:\n{result}"
    );
    Ok(())
}

#[test]
fn test_rust_scalar_description_stays_inside_its_comment() -> Result<()> {
    let schema = r#"
        """
        An amount of money
        in cents
        """
        scalar Money
        type Query { price: Money }
    "#;

    let result = generate_rust_graphql(schema, "types")?;

    assert!(
        result.contains("/// Custom scalar type: An amount of money\n/// in cents\n#[derive("),
        "description leaves the comment:\n{result}"
    );
    Ok(())
}

/// The part of webonyx/graphql-php that the generated types use, with its two rules that matter
/// here: a type has one instance per name, and nothing calls the functions in a config before the
/// types exist.
const WEBONYX: &str = r#"
namespace GraphQL\Type\Definition {
    abstract class Type
    {
        public static array $instances = [];
        public function __construct(public array $config)
        {
            $name = $config['name'];
            if (isset(self::$instances[$name])) {
                throw new \LogicException("two instances of $name");
            }
            self::$instances[$name] = $this;
        }
        public static function __callStatic(string $name, array $arguments): array
        {
            return [$name, ...$arguments];
        }
    }
    class ObjectType extends Type {}
    class InterfaceType extends Type {}
    class UnionType extends Type {}
    class EnumType extends Type {}
    class InputObjectType extends Type {}
    class CustomScalarType extends Type {}
    class Directive
    {
        public function __construct(public array $config) {}
    }
}
namespace GraphQL\Type {
    class Schema
    {
        public function __construct(public array $config) {}
    }
}
namespace GraphQL {
    class GraphQL
    {
        public static function getStandardDirectives(): array
        {
            return ['skip' => new Type\Definition\Directive(['name' => 'skip'])];
        }
    }
}
"#;

/// Build the generated schema and evaluate `expression`, which has the types by name in `$types`
/// and the schema in `$schema`.
fn evaluate_php_schema(schema: &str, expression: &str) -> Result<String> {
    let directory = tempfile::tempdir()?;
    std::fs::write(directory.path().join("webonyx.php"), format!("<?php\n{WEBONYX}"))?;
    let code = generate_php_graphql(schema, "all")?;
    std::fs::write(directory.path().join("schema.php"), &code)?;
    std::fs::write(
        directory.path().join("main.php"),
        format!(
            "<?php\nrequire __DIR__ . '/webonyx.php';\nrequire __DIR__ . '/schema.php';\n\
             $schema = GraphQL\\AppSchema::build();\n\
             // A function in a config can create further types.\n\
             for ($seen = -1; $seen !== count(GraphQL\\Type\\Definition\\Type::$instances);) {{\n    \
             $seen = count(GraphQL\\Type\\Definition\\Type::$instances);\n    \
             foreach (GraphQL\\Type\\Definition\\Type::$instances as $type) {{\n        \
             foreach (['fields', 'types', 'interfaces'] as $key) {{\n            \
             if (($type->config[$key] ?? null) instanceof Closure) {{\n                \
             $type->config[$key] = $type->config[$key]();\n            }}\n        }}\n    }}\n}}\n\
             $types = GraphQL\\Type\\Definition\\Type::$instances;\n\
             echo json_encode({expression}, JSON_THROW_ON_ERROR);\n"
        ),
    )?;
    let output = std::process::Command::new("php")
        .arg(directory.path().join("main.php"))
        .output()?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        output.status.success(),
        "{stdout}\n{}\n{code}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(stdout)
}

#[test]
fn php_types_that_refer_to_each_other_have_one_instance() -> Result<()> {
    let schema = r"
        type User { id: ID! friends: [User!]! posts: [Post] }
        type Post { author: User! }
        input Filter { and: Filter }
        type Query { user: User post(filter: Filter): Post }
    ";
    let result = evaluate_php_schema(
        schema,
        "[$types['User']->config['fields']['friends']['type'][1][1][1] === $types['User'], \
         $types['Post']->config['fields']['author']['type'][1] === $types['User'], \
         $types['Filter']->config['fields']['and']['type'] === $types['Filter'], \
         $schema->config['query'] === $types['Query'], count($types)]",
    )?;
    assert_eq!(result, "[true,true,true,true,4]");
    Ok(())
}

#[test]
fn php_fields_have_their_arguments_resolvers_and_documentation() -> Result<()> {
    let schema = r#"
        directive @auth(role: String = "admin") on FIELD_DEFINITION
        directive @key on OBJECT | INTERFACE | ENUM | FIELD_DEFINITION
        directive @specifiedBy(url: String!) on SCALAR
        directive @deprecated(reason: String = "No longer supported") on FIELD_DEFINITION
        enum Order { ASC DESC }
        type Item { id: ID! }
        type Query {
            "All $items"
            items(first: Int = 10, order: Order = DESC, tags: [String!] = ["a", "b"]): [Item] @deprecated(reason: "Use it's successor")
        }
    "#;
    let field = evaluate_php_schema(
        schema,
        "(function ($field) { \
            return [array_map(fn ($argument) => $argument['defaultValue'], $field['args']), $field['description'], \
                $field['deprecationReason'], $field['resolve'][0]::class, $field['resolve'][1]]; \
        })($types['Query']->config['fields']['items'])",
    )?;
    assert_eq!(
        field,
        r#"[{"first":10,"order":"DESC","tags":["a","b"]},"All $items","Use it's successor","GraphQL\\Resolvers\\QueryResolver","items"]"#
    );
    let directives = evaluate_php_schema(
        schema,
        "array_map(fn ($directive) => [$directive->config['name'], $directive->config['locations'] ?? null], \
         $schema->config['directives'])",
    )?;
    assert_eq!(
        directives,
        r#"[["skip",null],["auth",["FIELD_DEFINITION"]],["key",["OBJECT","INTERFACE","ENUM","FIELD_DEFINITION"]],["specifiedBy",["SCALAR"]]]"#
    );
    Ok(())
}

#[test]
fn php_objects_name_their_interfaces_and_the_schema_lists_every_type() -> Result<()> {
    let schema = r"
        interface Node { id: ID! }
        type User implements Node { id: ID! }
        type Query { node: Node }
    ";
    let result = evaluate_php_schema(
        schema,
        "[$types['User']->config['interfaces'][0] === $types['Node'], \
         in_array($types['User'], $schema->config['types'], true)]",
    )?;
    assert_eq!(result, "[true,true]");
    Ok(())
}

#[test]
fn php_root_types_and_interfaces_name_their_interfaces() -> Result<()> {
    let schema = r"
        interface Node { id: ID! }
        interface Resource implements Node { id: ID! url: String }
        type Image implements Resource & Node { id: ID! url: String }
        type Query implements Node { id: ID! image: Image }
    ";
    let names =
        "fn ($name) => array_map(fn ($type) => $type->config['name'], $types[$name]->config['interfaces'] ?? [])";
    let result = evaluate_php_schema(
        schema,
        &format!("array_map({names}, ['Query', 'Resource', 'Image', 'Node'])"),
    )?;
    assert_eq!(result, r#"[["Node"],["Node"],["Node","Resource"],[]]"#);
    Ok(())
}

#[test]
fn php_refuses_an_interface_that_the_schema_does_not_declare() {
    let schema = "interface Resource implements Node { id: ID! } type Query { resource: Resource }";
    let error = format!("{:#}", generate_php_graphql(schema, "types").expect_err("no `Node`"));
    assert!(error.contains("'Node'"), "{error}");
}

/// `Enum` was `EnumType`, the name of the imported base class, and `user` and `User` are one name in PHP.
#[test]
fn php_type_names_do_not_clash_with_the_library_or_each_other() -> Result<()> {
    let schema = r"
        type Enum { id: ID }
        type Object { id: ID }
        type User { id: ID }
        type user { id: ID }
        type UserInput { id: ID }
        input User_ { id: ID }
        type Schema { id: ID }
        scalar Interface
        union Union = Enum | Object
        type Query { enum: Enum object: Object a: User b: user c: UserInput d: Schema e: Interface f: Union }
    ";
    let result = evaluate_php_schema(schema, "array_map(fn ($type) => $type::class, $types)")?;
    assert!(result.contains(r#""Enum":"GraphQL\\Types\\EnumType""#), "{result}");
    assert!(result.contains(r#""User":"GraphQL\\Types\\UserType""#), "{result}");
    assert!(result.contains(r#""user":"GraphQL\\Types\\userType2""#), "{result}");
    Ok(())
}

#[test]
fn php_documentation_of_a_recursive_type_ends() -> Result<()> {
    let schema = r"
        type User { id: ID! friends: [User!]! }
        union Result = User | Other
        type Other { result: Result }
        input Filter { and: Filter }
        type Query { user(filter: Filter): User result: Result }
    ";
    let result = generate_php_graphql(schema, "resolvers")?;
    assert!(
        result.contains("@return array{id: string, friends: list<array<string, mixed>>}|null"),
        "{result}"
    );
    assert!(
        result.contains("@param array{filter?: array{and?: array<string, mixed>|null}|null} $args"),
        "{result}"
    );
    Ok(())
}

#[test]
fn php_refuses_a_type_that_the_schema_does_not_declare() {
    let result = generate_php_graphql("type Query { user: Missing }", "types");
    assert!(result.is_err_and(|error| error.to_string().contains("Missing")));
}

/// A schema that the Rust code has to give again, line by line in the spelling of async-graphql.
///
/// It leaves out what the Rust code cannot give: a default of an input object or a custom scalar,
/// applied directives except `@deprecated` on a field or an enum value, and an interface that
/// implements an interface. A deprecation reason here has no quote, because async-graphql 7.2 writes
/// one into the SDL without an escape.
const RUST_ROUND_TRIP_SCHEMA: &str = r#"
scalar DateTime
enum Role {
    ADMIN
    GUEST @deprecated(reason: "Use ADMIN")
}
interface Node {
    id: ID!
    parent: Node
}
interface Author {
    articles(after_id: ID, first: Int! = 5): [String!]!
}
type Employee implements Node {
    id: ID!
    parent: Node
    user_name: String!
    myURL: String
    tags: [String!]!
    notes: [String]
    manager: Employee
    role: Role!
    hired: DateTime
    posts(first: Int! = 10, after_id: ID): [HTTPError!]!
}
type Guest implements Author {
    articles(after_id: ID, first: Int! = 5): [String!]!
}
type HTTPError {
    code: Int! @deprecated(reason: "Use reason")
    query: Query
}
input user_filter {
    user_name: String = "a \"quoted\" name"
    not: user_filter
    ids: [ID!] = ["1", "2"]
    roles: [Role!]! = [GUEST]
    score: Float = 1.5
    active: Boolean! = true
}
union Result = Employee | HTTPError
type Query {
    employee(id: ID!, filter: user_filter): Employee
    node(id: ID!): Node
    search: [Result!]!
}
type Mutation {
    rename(user_name: String!): Employee!
}
type Subscription {
    changes(roles: [Role!] = [ADMIN], limit: Int = 20): [Employee!]
}
"#;

fn run_generated_rust(code: &str) -> Result<()> {
    let _guard = RUST_CARGO_VALIDATION_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let validator = QualityValidator::new(TargetLanguage::Rust);
    let report = validator.validate_all(code)?;
    assert!(report.is_valid(), "the code should validate cleanly: {report}\n{code}");
    validator.run_rust_tests(code)?;
    Ok(())
}

#[test]
fn test_rust_schema_has_the_sdl_of_its_source() -> Result<()> {
    let code = generate_rust_graphql(RUST_ROUND_TRIP_SCHEMA, "all")?;
    let test = format!(
        r##"
#[cfg(test)]
mod round_trip {{
    use std::collections::{{BTreeMap, BTreeSet}};

    const SOURCE: &str = r#"{RUST_ROUND_TRIP_SCHEMA}"#;

    /// The lines of each definition, by its first line.
    fn definitions(sdl: &str) -> BTreeMap<&str, BTreeSet<&str>> {{
        let mut definitions: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        let mut header = "";
        for line in sdl.lines().filter(|line| !line.is_empty() && *line != "}}") {{
            if line.starts_with(char::is_whitespace) {{
                definitions.entry(header).or_default().insert(line.trim());
            }} else {{
                header = line;
                definitions.entry(header).or_default();
            }}
        }}
        definitions
    }}

    #[test]
    fn every_definition_of_the_source_is_in_the_schema() {{
        let sdl = super::build_schema().sdl();
        let actual = definitions(&sdl);
        let expected = definitions(SOURCE);
        assert_eq!(expected.len(), 12, "{{expected:?}}");
        for (header, lines) in expected {{
            assert_eq!(actual.get(header), Some(&lines), "{{header}}\n{{sdl}}");
        }}
    }}
}}
"##
    );
    run_generated_rust(&(code + &test))
}

#[test]
fn test_rust_partial_outputs_compile_as_sibling_modules() -> Result<()> {
    let mut code = String::new();
    for module in ["types", "resolvers", "schema"] {
        let part = generate_rust_graphql(RUST_ROUND_TRIP_SCHEMA, module)?;
        code.push_str(&format!("pub mod {module} {{\n{part}}}\n"));
    }
    run_generated_rust(&code)
}
