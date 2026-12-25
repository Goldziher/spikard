//! The GraphQL router of the Elixir preview, run with stand-ins for the package and the resolvers.

use spikard_cli::codegen::generate_elixir_graphql;
use std::process::Command;
use tempfile::tempdir;

fn assert_contains(code: &str, expected: &[&str]) {
    for text in expected {
        assert!(code.contains(text), "no {text:?} in:\n{code}");
    }
}

const GRAPHQL: &str = "
type Query {
  health: Int!
  user(id: ID): String
}

type Mutation {
  rename(id: ID!, name: String): String
}
";

#[test]
fn graphql_fields_without_arguments_have_no_argument_names() {
    let code = generate_elixir_graphql(GRAPHQL, "schema").expect("generation should succeed");
    assert_contains(
        &code,
        &[
            "{:ok, args} <- normalize_args(arguments, [])",
            "{:ok, args} <- normalize_args(arguments, [\"id\", \"name\"])",
        ],
    );
    assert!(!code.contains("[[]]"), "{code}");
}

/// Stands in for the package and for the resolvers, which answer with their name and arguments.
const GRAPHQL_STUBS: &str = r#"
defmodule Spikard.Router do
  defmacro __using__(_opts) do
    quote do
      import Spikard.Router
    end
  end

  defmacro post(_path, _handler), do: nil
end

defmodule Spikard.Request do
  @type t :: map()
  def get_body(request), do: request
end

defmodule Spikard.Response do
  @type t :: map()
  def json(body, opts \\ []), do: %{status: Keyword.get(opts, :status, 200), body: body}
end

defmodule GeneratedGraphQL.Resolvers.Query do
  def health(args, _request), do: {:ok, {:health, args}}
  def user(args, _request), do: {:ok, {:user, args}}
end

defmodule GeneratedGraphQL.Resolvers.Mutation do
  def rename(args, _request), do: {:ok, {:rename, args}}
end
"#;

/// Each query with the operation name, the variables and the answer.
const GRAPHQL_REQUESTS: &str = r##"
answered = [
  {"{ health }", nil, %{}, "health", {:health, %{}}},
  {"{ health { user } }", nil, %{}, "health", {:health, %{}}},
  {"{ user: health }", nil, %{}, "user", {:health, %{}}},
  {"# user\n{ health }", nil, %{}, "health", {:health, %{}}},
  {"query user { health }", "user", %{}, "health", {:health, %{}}},
  {"query Q($x: ID!) { user(id: $x) { health } }", nil, %{"x" => 7, "id" => 8}, "user", {:user, %{id: 7}}},
  {"query Q($x: ID) { user(id: $x) }", nil, %{}, "user", {:user, %{}}},
  {"fragment F on User { health } query { user { ...F } }", nil, %{}, "user", {:user, %{}}},
  {"query A { user } mutation B($n: String) { rename(name: $n) }", "B", %{"n" => "a"}, "rename",
   {:rename, %{name: "a"}}}
]

for {query, operation_name, variables, key, result} <- answered do
  request = %{"query" => query, "operationName" => operation_name, "variables" => variables}
  expected = %{status: 200, body: %{"data" => %{key => result}}}
  actual = GeneratedGraphQL.handle_graphql(request)
  if actual != expected, do: raise("#{query}: #{inspect(actual)}")
end

refused = [
  {"{ nobody { health } }", nil, "Unable to resolve query root field"},
  {"mutation { health }", nil, "Unable to resolve mutation root field"},
  {"subscription { health }", nil, "Unable to resolve subscription root field"},
  {"query Q($x: ID) { user(ident: $x) }", nil, "The root field has no argument \"ident\""},
  {"query Q($x: ID) { health(id: $x) }", nil, "The root field has no argument \"id\""},
  {"{ health user }", nil, "more than one root field"},
  {"{ health { user } user }", nil, "more than one root field"},
  {"{ ...F } fragment F on Query { health }", nil, "a fragment at the root"},
  {"{ health @skip(if: $skip) }", nil, "a directive on a root field"},
  {"query Q @live { health }", nil, "a directive on an operation"},
  {"query Q($x: ID = 1) { user(id: $x) }", nil, "a default value for a variable"},
  {"{ user(id: \"} health\") }", nil, "an argument that is not a variable"},
  {"query A { user } query B { health }", nil, "The operation name must select one operation"},
  {"query A { user } query B { health }", "health", "The operation name must select one operation"},
  {"{ health", nil, "Invalid GraphQL document"},
  {"health", nil, "Invalid GraphQL document"}
]

for {query, operation_name, reason} <- refused do
  request = %{"query" => query, "operationName" => operation_name}
  %{status: 400, body: %{"errors" => [%{"message" => message}]}} = GeneratedGraphQL.handle_graphql(request)
  if not String.contains?(message, reason), do: raise("#{query}: #{message}")
end

IO.puts("#{length(answered)} answered, #{length(refused)} refused")
"##;

/// An atom that no loaded code has makes `String.to_existing_atom/1` raise. The run below cannot show
/// that, because compiling the source creates the atoms in the same VM.
#[test]
fn graphql_keywords_become_literal_atoms() {
    let code = generate_elixir_graphql(GRAPHQL, "schema").expect("generation should succeed");
    assert!(!code.contains("to_existing_atom"), "{code}");
    for kind in ["query", "mutation", "subscription"] {
        assert_contains(
            &code,
            &[&format!(
                "defp parse_operation([\"{kind}\" | header], selection), do: operation(:{kind}, header, selection)"
            )],
        );
    }
}

#[test]
fn graphql_runs_the_root_field_of_the_document() {
    let directory = tempdir().expect("temp dir");
    let code = generate_elixir_graphql(GRAPHQL, "schema").expect("generation should succeed");
    for (name, content) in [
        ("stubs.ex", GRAPHQL_STUBS),
        ("graphql.ex", code.as_str()),
        ("requests.exs", GRAPHQL_REQUESTS),
    ] {
        std::fs::write(directory.path().join(name), content).expect("write file");
    }
    let output = Command::new("elixir")
        .args(["-r", "stubs.ex", "-r", "graphql.ex", "requests.exs"])
        .current_dir(directory.path())
        .output()
        .expect("elixir should run");
    assert!(
        output.status.success(),
        "{}\n{code}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("9 answered, 16 refused"), "{stdout}");
}
