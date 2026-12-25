//! Loads the modules generated from a GraphQL schema with the tools of their language, because the text
//! of a module does not show whether its types resolve.

#[path = "support/quality.rs"]
mod quality;

use quality::QualityValidator;
use spikard_cli::codegen::{
    TargetLanguage, generate_python_graphql, generate_ruby_graphql, generate_typescript_graphql,
};
use std::path::Path;
use std::process::Command;
use tempfile::tempdir;

/// `Post` comes before `User` in the output and both refer to each other, and `Company` is reachable
/// only through the interface, which the root type implements too.
const SCHEMA: &str = r#"
scalar DateTime
scalar Money

interface Node {
  id: ID!
}

enum Role {
  ADMIN
  GUEST
  ROOT @deprecated(reason: "Use ADMIN")
}

input UserFilter {
  namePrefix: String
  role: Role = GUEST
}

type User implements Node {
  id: ID!
  name: String!
  posts(first: Int! = 10): [Post!]!
  nick: String @deprecated(reason: "Use name")
  hash: String
}

type Post {
  title: String!
  author: User!
  related: [Post]
}

type Company implements Node {
  id: ID!
  createdAt: DateTime
  revenue: Money
}

union SearchResult = User | Post

type Query implements Node {
  id: ID!
  user(id: ID!): User
  allUsers(filter: UserFilter, limit: Int = 20, nameLike: String, role: Role = ADMIN): [User!]!
  findUsers(filter: UserFilter = { namePrefix: "A", role: ADMIN }): [User!]!
  search(text: String!, limit: Int): [SearchResult!]!
  node(id: ID!): Node
  price(at: DateTime): Money
}

type Mutation {
  user(id: ID!, name: String): User
}

type Subscription {
  userCreated(role: Role): User!
}
"#;

const RUBY_CHECK: &str = r#"# frozen_string_literal: true

require_relative 'generated'

def expect(name, expected, actual)
  raise %(#{name}: expected #{expected.inspect}, got #{actual.inspect}) unless expected == actual
end

class QueryType
  AUTHOR = { __type: 'User', id: '1', name: 'Ada', hash: 'a1' }.freeze
  POST = { __type: 'Post', title: 'Notes', author: AUTHOR, related: [nil] }.freeze

  def user(id:)
    AUTHOR.merge(id:, posts: [POST])
  end

  def all_users(limit:, filter: nil, name_like: nil, role: nil)
    [AUTHOR.merge(name: [filter&.role, limit, name_like.inspect, role].join(' '))]
  end

  def find_users(filter: nil)
    [AUTHOR.merge(name: [filter.name_prefix, filter.role].join(' '))]
  end

  def search(text:, limit: nil)
    [AUTHOR, POST].first(limit || text.length)
  end

  def node(id:)
    { __type: 'Company', id: }
  end
end

class AppSchema
  def self.resolve_type(_type, object, _context)
    Types.const_get(object.fetch(:__type))
  end
end

def execute(query)
  result = AppSchema.execute(query).to_h
  raise result['errors'].inspect if result.key?('errors')

  result['data']
end

expect('root fields', %w[id user allUsers findUsers search node price], AppSchema.query.fields.keys)
expect('mutation fields', %w[user], AppSchema.mutation.fields.keys)
expect('subscription fields', %w[userCreated], AppSchema.subscription.fields.keys)
expect('list type', '[Post]', Types::Post.fields['related'].type.to_type_signature)
expect('deprecated field', 'Use name', Types::User.fields['nick'].deprecation_reason)
expect('deprecated value', 'Use ADMIN', Types::Role.values['ROOT'].deprecation_reason)
expect('default value', 10, Types::User.fields['posts'].arguments['first'].default_value)
expect('interfaces of the root type', %w[Node], AppSchema.query.interfaces.map(&:graphql_name))
raise 'the schema has no definition' if AppSchema.to_definition.empty?

execute(GraphQL::Introspection::INTROSPECTION_QUERY)

expect(
  'cyclic types',
  { 'user' => { 'posts' => [{ 'author' => { 'name' => 'Ada' }, 'related' => [nil] }] } },
  execute('{ user(id: 1) { posts { author { name } related { title } } } }')
)
expect(
  'omitted arguments',
  { 'allUsers' => [{ 'name' => ' 20 nil ADMIN' }] },
  execute('{ allUsers { name } }')
)
expect(
  'arguments',
  { 'allUsers' => [{ 'name' => 'GUEST 5 "A" ROOT' }] },
  execute('{ allUsers(filter: {}, limit: 5, nameLike: "A", role: ROOT) { name } }')
)
expect(
  'default of an input object',
  { 'findUsers' => [{ 'name' => 'A ADMIN' }] },
  execute('{ findUsers { name } }')
)
expect(
  'field with the name of a built-in method',
  { 'user' => { 'hash' => 'a1' } },
  execute('{ user(id: 1) { hash } }')
)
expect(
  'union',
  { 'search' => [{ 'name' => 'Ada' }, { 'title' => 'Notes' }] },
  execute('{ search(text: "ab") { ... on User { name } ... on Post { title } } }')
)
expect(
  'interface',
  { 'node' => { 'id' => '7', '__typename' => 'Company' } },
  execute('{ node(id: 7) { id __typename ... on Company { createdAt } } }').then do |data|
    { 'node' => data['node'].except('createdAt') }
  end
)
"#;

const PYTHON_CHECK: &str = r#"import asyncio
import importlib
import inspect
import pathlib

package = pathlib.Path("generated")
package.mkdir()
(package / "__init__.py").touch()
for name in ("types", "resolvers"):
    pathlib.Path(f"generated_{name}.py").rename(package / f"{name}.py")

types = importlib.import_module("generated.types")
resolvers = importlib.import_module("generated.resolvers")

assert types.DateTime is str
assert set(types.Node.split(" | ")) == {"Company", "User"}

parameters = inspect.signature(resolvers.resolve_all_users).parameters
for name in ("filter", "limit", "nameLike", "role"):
    assert parameters[name].default is None, name
assert inspect.signature(resolvers.resolve_search).parameters["text"].default is inspect.Parameter.empty

for resolver, arguments in (
    (resolvers.resolve_all_users, {}),
    (resolvers.resolve_query_user, {"id": "1"}),
    (resolvers.resolve_mutation_user, {"id": "1"}),
):
    try:
        asyncio.run(resolver({}, None, **arguments))
    except NotImplementedError:
        continue
    raise AssertionError(f"{resolver.__name__} is implemented")
"#;

/// Needs the `graphql` gem, which is no dependency of a package in this repository.
#[test]
fn ruby_schema_loads_and_answers_queries() {
    let dir = tempdir().expect("temp dir");
    let code = generate_ruby_graphql(SCHEMA, "all").expect("Ruby module");
    std::fs::write(dir.path().join("generated.rb"), code).expect("write the module");

    QualityValidator::new(TargetLanguage::Ruby)
        .run_models(dir.path(), RUBY_CHECK)
        .expect("the generated schema should answer queries");
}

#[test]
fn ruby_module_passes_the_quality_gates() {
    let code = generate_ruby_graphql(SCHEMA, "all").expect("Ruby module");
    let report = QualityValidator::new(TargetLanguage::Ruby)
        .validate_all(&code)
        .expect("validation should run");
    assert!(report.is_valid(), "{report}\n{code}");
}

#[test]
fn ruby_signatures_are_valid_rbs() {
    let dir = tempdir().expect("temp dir");
    let file = dir.path().join("generated.rbs");
    let signatures = generate_ruby_graphql(SCHEMA, "rbs").expect("signatures");
    std::fs::write(&file, &signatures).expect("write the signatures");

    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/ruby");
    let output = Command::new("bundle")
        .args(["exec", "rbs", "parse"])
        .arg(&file)
        .current_dir(package)
        .output()
        .expect("run rbs");
    assert!(
        output.status.success(),
        "{}{}\n{signatures}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn python_types_and_resolvers_fit_together() {
    let dir = tempdir().expect("temp dir");
    std::fs::write(dir.path().join("__init__.py"), "").expect("write the package");
    for target in ["types", "resolvers"] {
        let code = generate_python_graphql(SCHEMA, target).expect("Python module");
        std::fs::write(dir.path().join(format!("{target}.py")), code).expect("write the module");
    }

    QualityValidator::new(TargetLanguage::Python)
        .check_project(dir.path())
        .expect("the resolvers should type-check against the types");
}

#[test]
fn python_resolvers_accept_a_call_without_the_nullable_arguments() {
    let dir = tempdir().expect("temp dir");
    for target in ["types", "resolvers"] {
        let code = generate_python_graphql(SCHEMA, target).expect("Python module");
        std::fs::write(dir.path().join(format!("generated_{target}.py")), code).expect("write the module");
    }

    QualityValidator::new(TargetLanguage::Python)
        .run_models(dir.path(), PYTHON_CHECK)
        .expect("the resolvers should import and accept the call");
}

#[test]
fn typescript_types_and_resolvers_fit_together() {
    let dir = tempdir().expect("temp dir");
    // `check_project` starts at `handlers.ts`.
    for (target, file) in [("types", "types.ts"), ("resolvers", "handlers.ts")] {
        let code = generate_typescript_graphql(SCHEMA, target).expect("TypeScript module");
        std::fs::write(dir.path().join(file), code).expect("write the module");
    }

    QualityValidator::new(TargetLanguage::TypeScript)
        .check_project(dir.path())
        .expect("the resolvers should type-check against the types");
}
