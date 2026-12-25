<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:07b7b148062895340e523b81a9a8106ef4b7efd78315ea7cf962f5acce90afe8
Source-Hash: blake3:fbb4b566b7292cbd258e6bf82cc3e86cd278d1303c06c2005928a4fea76de1fc
Schema-Version: v1
-->

# Spikard MCP Tools

Tools exposed by `spikard mcp`. `language` is `python`, `typescript`, `rust`, `ruby`, `php` or `elixir`, and defaults to `python` where it is optional. The tool list that the installed server returns is authoritative.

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
