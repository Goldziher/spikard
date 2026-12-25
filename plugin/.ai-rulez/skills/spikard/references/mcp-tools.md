# Spikard MCP Tools

Tools exposed by `spikard mcp`. `language` is `python`, `typescript`, `rust`, `ruby`, `php` or `elixir`, and is required unless `spikard.toml` names one; `init_project` defaults to `python`. `out` is a directory. `stdout: true`, of the tools that list it, returns the code in `inline_code` instead of writing it. Every generator also takes `dry_run`, `check` (fails with `stale_output` if a run would change a file), `diff` (returns the changes as a patch) and `force`. The tool list that the installed server returns is authoritative.

## `init_project`

Params:

- `name`: project name
- `language`: optional
- `directory`: optional base directory, default `.` before appending `name`
- `here`: optional; create the project in `directory` itself
- `from`: optional; OpenAPI, AsyncAPI, OpenRPC, GraphQL or Protobuf schema to start from. Its code is generated in the same call

Returns created files and next steps.

## `generate_project`

Generates everything that `spikard.toml` lists. No required params.

## `generate_openapi`

Params:

- `schema`
- `language`: optional
- `out`: optional, default `generated`
- `stdout`: optional
- `dto`: optional
- `strict`: optional; fail if the code does not carry a construct of the schema, instead of warning

Writes models, routes and a file for your handlers. Later calls keep the handlers.

Supported DTO values:

- Python: `dataclass`, `msgspec`
- TypeScript: `zod`
- Ruby: `dry-schema`
- Rust: `serde`
- PHP: `readonly-class`

Elixir has no DTO option.

## `generate_asyncapi_handlers`

Params:

- `schema`
- `language`: optional; `python`, `typescript`, `rust` or `ruby`
- `out`: optional, default `generated`
- `dto`: optional, same language-specific rules as OpenAPI

## `generate_jsonrpc`

Params:

- `schema`
- `language`: optional
- `out`: optional, default `generated`

## `generate_graphql`

Params:

- `schema`
- `language`: optional
- `out`: optional, default `generated`
- `stdout`: optional
- `target`: optional, `all` (default), `types`, `resolvers` or `schema`

## `generate_protobuf`

Params:

- `schema`
- `language`: optional
- `out`: optional, default `generated`
- `stdout`: optional
- `target`: optional, `all` (default), `messages` or `services`
- `include`: optional list of import directories

## `validate`

Checks whether code can be generated from a schema. Read-only.

Params:

- `kind`: `openapi`, `asyncapi`, `openrpc`, `graphql`, `protobuf` or `sql`
- `spec`: path to the schema; for `sql`, a file or directory with annotated queries
- `language`: optional, default every language
- `schema`: DDL paths, required for `sql` and refused for the others
- `dialect`: optional, `sql` only
- `include`: optional, `protobuf` only

Returns `valid`, `spec_version` and `diagnostics`. A diagnostic has `severity`, `message`, `languages` and a `location` with `line` and `column`, or a JSON `pointer`. An invalid schema is a result with `valid: false`, not a tool error.

## `generate_sql`

Preview. Write route metadata, an OpenAPI 3.1 document and a language sidecar for annotated SQL, as JSON. It writes no handler code: pass the OpenAPI document to `generate_openapi` for handler skeletons.

Required parameters: `queries` (annotated SQL file or directory), `schema` (nonempty array of DDL paths), `language` (one language).
Optional: `dialect` (`postgresql`, `mysql`, `sqlite`, `mssql`, `oracle`, `snowflake`; default `postgresql`), `out` (default `generated`), `decimal_mode` (`string-pattern` or `number`), `strict`, `no_openapi`, `api_title`, `api_version`.
Query routing annotations use `-- @http <METHOD> <PATH>`. Prefer lossless `string-pattern` decimals.

## `doctor`

Finds the language tools of a project, runs its type checks, linters and builds, and reports what is missing or failed. It is the only tool that runs programs.

Params:

- `directory`: optional, default `.`
- `languages`: optional list; default every language with a manifest in the project

## `explain_error`

Params:

- `code`: the `code` of an error report

Returns `meaning`, `explanation`, `fixes` and the `exit_code` of the CLI. Read-only.

## `get_features`

No params. Returns the feature summary and binding hints.
