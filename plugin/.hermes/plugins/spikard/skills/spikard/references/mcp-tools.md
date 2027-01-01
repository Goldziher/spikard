<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:0824d00ab1233d41db33a39fa827414f86bfd3fdcab603b104f242044e379f16
Source-Hash: blake3:27ec75d1a0cfde94f627b2671f2444528149bad846ceaacf887d65f0b36d822a
Schema-Version: v1
-->

# MCP tools

The plugin starts the server. To connect another client, install the [command](codegen.md) and let the client run it over stdio:

```bash
spikard mcp
```

The server needs a project root: the roots of the client, `--root`, or a `spikard.toml` in the working directory. Every path in a call is relative to it, and a path that leaves it is refused. `--transport http` serves over HTTP with a bearer token instead.

The tool list of the running server is authoritative. A parameter without `(required)` is optional. An error has the form that [codegen.md](codegen.md#errors) shows.

## Common parameters

- `language`: `python`, `typescript`, `rust`, `ruby`, `php` or `elixir`. Required unless `spikard.toml` names one
- `out`: directory to write to. The default is `out` of `spikard.toml`, else `generated`
- `stdout`: return the code in `inline_code` and write nothing. Only for the tools that list it
- `dry_run`: return the action for every file and write nothing
- `check`: write nothing, and fail with `stale_output` if a run would change a file
- `diff`: write nothing, and return what a run would change as a patch. Not together with `check`
- `force`: replace files that Spikard did not generate, and handler skeletons that may have been edited. Ask the user first

## `init_project`

Creates a project and returns the files and the next steps. Read [the state of the generated code](codegen.md#state-of-the-generated-code) first.

- `name` (required): name of the project
- `language`: the default is `python`
- `directory`: directory that gets the project directory. The default is `.`
- `here`: create the project in `directory` itself
- `from`: OpenAPI, AsyncAPI, OpenRPC, GraphQL or Protobuf schema to start from
- `dry_run`, `force`: see [Common parameters](#common-parameters)

## `generate_project`

Generates everything that `spikard.toml` lists.

- `dry_run`, `check`, `diff`, `force`: see [Common parameters](#common-parameters)

## `generate_openapi`

- `schema` (required): path to the document
- `dto`: `dataclass` or `msgspec` for Python, `zod` for TypeScript, `dry-schema` for Ruby, `serde` for Rust, `readonly-class` for PHP
- `strict`: fail if the schema has something that the code does not carry
- `language`, `out`, `stdout`, `dry_run`, `check`, `diff`, `force`: see [Common parameters](#common-parameters)

## `generate_asyncapi_handlers`

Has no output for PHP and Elixir.

- `schema` (required): path to the document
- `dto`: as for `generate_openapi`
- `language`, `out`, `dry_run`, `check`, `diff`, `force`: see [Common parameters](#common-parameters)

## `generate_jsonrpc`

- `schema` (required): path to the OpenRPC document
- `language`, `out`, `dry_run`, `check`, `diff`, `force`: see [Common parameters](#common-parameters)

## `generate_graphql`

- `schema` (required): path to SDL or introspection JSON
- `target`: `all` (default), `types`, `resolvers`, `schema`, or `rbs` for Ruby
- `language`, `out`, `stdout`, `dry_run`, `check`, `diff`, `force`: see [Common parameters](#common-parameters)

## `generate_protobuf`

- `schema` (required): path to the `.proto` file
- `target`: `all` (default), `messages` or `services`
- `include`: list of directories for imports
- `language`, `out`, `stdout`, `dry_run`, `check`, `diff`, `force`: see [Common parameters](#common-parameters)

## `generate_sql`

Writes route metadata, an OpenAPI 3.1 document and a map of the query functions as JSON, no handler. Pass the OpenAPI document to `generate_openapi` for handlers. A query gets its route from a comment `-- @http GET /users/{id}`.

- `queries` (required): file or directory with annotated queries
- `schema` (required): list of files with the table definitions
- `dialect`: `postgresql` (default), `mysql`, `sqlite`, `mssql`, `oracle` or `snowflake`
- `decimal_mode`: `string-pattern` keeps the precision of a decimal, `number` does not
- `strict`: reject a column type that would become any JSON
- `no_openapi`: write no OpenAPI document
- `api_title`, `api_version`: `info` of the OpenAPI document
- `language`, `out`, `dry_run`, `check`, `diff`, `force`: see [Common parameters](#common-parameters)

## `validate`

Checks whether code can be generated from a schema, and writes nothing. An invalid schema is a result with `valid: false` and `diagnostics`, not an error of the call.

- `kind` (required): `openapi`, `asyncapi`, `openrpc`, `graphql`, `protobuf` or `sql`
- `spec` (required): path to the schema. For `sql`, a file or directory with annotated queries
- `language`: the default is every language
- `schema`: list of files with the table definitions. Required for `sql`, refused for the others
- `dialect`: only for `sql`
- `include`: only for `protobuf`

## `doctor`

Finds the language tools of a project, runs its type checks, linters and builds, and reports what is missing or failed. No other tool runs programs.

- `directory`: the default is the project root
- `languages`: list of languages. The default is every language found in the directory

## `export_tools`

Returns the MCP tool definitions of an application, read from an OpenAPI 3.1 document. An operation is a tool if it has `x-spikard-tool` with a `name` and a `description`. It writes nothing. No format of a model provider exists.

- `spec` (required): path of the OpenAPI document

## `explain_error`

Returns the meaning, the fixes and the exit code of an error.

- `code` (required): `code` of an error report: `usage_error`, `path_outside_root`, `path_unresolvable`, `no_project_root`, `input_not_found`, `invalid_input`, `stale_output`, `write_conflict` or `internal_error`

## `get_features`

Returns the languages, packages, support tiers, install commands and generators of this version. It has no parameters.
