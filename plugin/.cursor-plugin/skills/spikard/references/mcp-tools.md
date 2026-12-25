<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:615714282081b014060fe789f6e3859202411567da00d815160007bc56a4afa7
Source-Hash: blake3:794c727549a5d50094a9288d5f57bee13bc4662978cba98f1d5680930162a4c8
Schema-Version: v1
-->

# Spikard MCP Tools

Tools exposed by `spikard mcp`. `language` is `python`, `typescript`, `rust`, `ruby`, `php` or `elixir`, and defaults to `python` where it is optional. The installed server's `tools/list` answer is authoritative.

## `init_project`

Params:

- `name`: project name
- `language`: optional
- `directory`: optional base directory, default `.` before appending `name`
- `schema_path`: optional; must exist, but the scaffold does not use its content. Call a `generate_*` tool with it afterwards.

Returns created files and next steps.

## `generate_openapi`

Params:

- `schema`
- `language`: optional
- `output`: optional; without it the result contains the code
- `dto`: optional

Supported DTO values:

- Python: `dataclass`, `msgspec`
- TypeScript: `zod`
- Ruby: `dry_schema`
- Rust: `serde`
- PHP: `readonly_class`

Elixir has no DTO option.

## `generate_asyncapi_handlers`

Params:

- `schema`
- `language`
- `output`
- `dto`: optional, same language-specific rules as OpenAPI

## `generate_jsonrpc`

Params:

- `schema`
- `language`: optional
- `output`: optional, default `handlers.<ext>` in the server's working directory

## `generate_graphql`

Params:

- `schema`
- `language`: optional
- `output`: optional, default `generated.<ext>` in the server's working directory
- `target`: optional, `all` (default), `types`, `resolvers` or `schema`

## `generate_protobuf`

Params:

- `schema`
- `language`: optional
- `output`
- `target`: optional, `all` (default), `messages` or `services`
- `include`: optional list of import directories

## `generate_php_dto`

Params:

- `output`: optional, default `src/Generated`

## `generate_asyncapi_fixtures`

Params:

- `schema`
- `output`: optional, default `testing_data`

## `generate_asyncapi_test_app`

Params:

- `schema`
- `language`
- `output`

## `generate_asyncapi_bundle`

Params:

- `schema`
- `output`: optional, default `.`

## `validate_asyncapi`

Params:

- `schema`

Returns a structured summary with title, version, primary protocol, and channel count.

## `generate_sql`

Generate route metadata and an OpenAPI 3.1 document from annotated SQL. It writes no handler code.

Required parameters: `queries` (annotated SQL file or directory), `schema` (nonempty array of DDL paths), `lang` (nonempty array of target languages).
Optional: `dialect` (`postgresql`, `mysql`, `sqlite`, `mssql`, `oracle`, `snowflake`; default `postgresql`), `output` (default `generated`), `decimal_mode` (`string-pattern` or `number`), `strict`, `no_openapi`, `api_title`, `api_version`.
Query routing annotations use `-- @http <METHOD> <PATH>`. Prefer lossless `string-pattern` decimals.

## `get_features`

No params. Returns the feature summary and binding hints.
