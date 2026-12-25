<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:e183643efd7156f05abd5510cbdcb184f6d4fe95daf5943d686175c402bc360f
Source-Hash: blake3:7a5f7851a1e1e076d97eddac7a5e20ec5527e9ca1eb23d4e1bf04dc0acedb51b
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
- `output`: optional directory; without it the result contains the code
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
- `language`: `python`, `typescript`, `rust` or `ruby`
- `output`: a directory
- `dto`: optional, same language-specific rules as OpenAPI

## `generate_jsonrpc`

Params:

- `schema`
- `language`: optional
- `output`: optional, a directory, default `rpc` in the project root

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

## `validate_asyncapi`

Params:

- `schema`

Returns a structured summary with title, version, primary protocol, and channel count.

## `generate_sql`

Preview. Write route metadata, an OpenAPI 3.1 document and a language sidecar for annotated SQL, as JSON. It writes no handler code: pass the OpenAPI document to `generate_openapi` for handler skeletons.

Required parameters: `queries` (annotated SQL file or directory), `schema` (nonempty array of DDL paths), `lang` (nonempty array of target languages).
Optional: `dialect` (`postgresql`, `mysql`, `sqlite`, `mssql`, `oracle`, `snowflake`; default `postgresql`), `output` (default `generated`), `decimal_mode` (`string-pattern` or `number`), `strict`, `no_openapi`, `api_title`, `api_version`.
Query routing annotations use `-- @http <METHOD> <PATH>`. Prefer lossless `string-pattern` decimals.

## `doctor`

Runs the type checks, linters and builds of a project and reports the tools that are missing.

Params:

- `directory`: optional, default `.`
- `languages`: optional list; default every language with a manifest in the project

## `get_features`

No params. Returns the feature summary and binding hints.
