<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:44aaef637519e9ad6583777cb5a03526630289cb77bb0ba0cf77999cd66fdb03
Source-Hash: blake3:20c089022da840c805ae014b658b2c26d62bcebee4c0fdb6129680d3414b2c9e
Schema-Version: v1
-->

# MCP tools

The plugin starts the server with the installed [command](codegen.md). Another client can run it over stdio:

```bash
spikard mcp
```

The server needs a project root: `--root`, the closest directory with a `spikard.toml`, or a root that the client names. Every path in a call is relative to it, and a path that leaves it is refused. `--transport http` serves over HTTP with a bearer token instead.

The tool list of the running server is authoritative. A parameter without `(required)` is optional. An error has the form that [codegen.md](codegen.md#errors) shows.

## Common parameters

- `language`: `python`, `typescript`, `rust`, `ruby`, `php` or `elixir`. The default is `python`
- `dry_run`: return the action for every file and write nothing
- `check`: write nothing, and fail with `stale_output` if a run would change a file
- `diff`: write nothing, and return the changes as a patch in `diff`. Not together with `check`
- `force`: replace files that Spikard did not generate, and handler skeletons that may have been edited. Ask the user first

The generators keep a handler file that exists, and replace the other files.

## `init_project`

Creates a project and returns the files and the next steps. Read [the state of the generated code](codegen.md#state-of-the-generated-code) first.

- `name` (required): name of the project
- `directory`: directory that gets the project directory. The default is `.`
- `language`, `dry_run`, `force`: see [Common parameters](#common-parameters)

## `generate_openapi`

- `schema` (required): path to the document
- `dto`: `dataclass` or `msgspec` for Python, `zod` for TypeScript, `dry-schema` for Ruby, `serde` for Rust, `readonly-class` for PHP
- `output`: directory for the models, the routes, the handlers, a client and tests. Without it, the result has a sketch of the code in `inline_code`, and `check` and `diff` fail
- `strict`: fail if the code does not carry a part of the document, instead of a warning
- `language`, `dry_run`, `check`, `diff`, `force`: see [Common parameters](#common-parameters)

## `generate_asyncapi_handlers`

- `schema`, `language`, `output` (required): path to the document, the language, without `php` and `elixir`, and the directory to write to
- `dto`: as for `generate_openapi`, without PHP
- `dry_run`, `check`, `diff`, `force`: see [Common parameters](#common-parameters)

## `generate_jsonrpc`

- `schema` (required): path to the OpenRPC document
- `output`: directory to write to. The default is `rpc`
- `language`, `dry_run`, `check`, `diff`, `force`: see [Common parameters](#common-parameters)

## `generate_graphql`

- `schema` (required): path to SDL or introspection JSON
- `target`: `all` (default), `types`, `resolvers`, `schema`, or `rbs` for Ruby
- `output`: file to write. The default is `generated.<ext>` in the project root
- `language`, `dry_run`, `check`, `diff`, `force`: see [Common parameters](#common-parameters)

## `generate_protobuf`

- `schema`, `output` (required): path to the `.proto` file, and the file to write
- `target`: `all` (default), `messages` or `services`
- `include`: list of directories for imports
- `language`, `dry_run`, `check`, `diff`, `force`: see [Common parameters](#common-parameters)

## `generate_php_dto`

Writes the PHP classes `Request` and `Response`.

- `output`: directory to write to. The default is `src/Generated`
- `dry_run`, `check`, `diff`, `force`: see [Common parameters](#common-parameters)

## `generate_sql`

Writes route metadata, an OpenAPI 3.1 document and a map of the query functions as JSON, no handler. Pass the OpenAPI document to `generate_openapi` for handlers. A query gets its route from a comment `-- @http GET /users/{id}`.

- `queries` (required): file or directory with annotated queries
- `schema` (required): list of files or directories with the table definitions
- `lang` (required): list of languages
- `dialect`: `postgresql` (default), `mysql`, `sqlite`, `mssql`, `oracle` or `snowflake`
- `decimal_mode`: `string-pattern` (default) keeps the precision of a decimal, `number` does not
- `strict`: reject a column type that would become any JSON
- `no_openapi`: write no OpenAPI document
- `api_title`, `api_version`: `info` of the OpenAPI document
- `output`: directory to write to. The default is `generated`
- `dry_run`, `check`, `diff`, `force`: see [Common parameters](#common-parameters)

## `validate_asyncapi`

Returns the title, the versions, the protocol and the number of channels of a valid document.

- `schema` (required): path to the document

## `generate_asyncapi_fixtures`

Writes test data for the messages of an AsyncAPI document.

- `schema` (required): path to the document
- `output`: directory to write to. The default is `testing_data`
- `dry_run`, `check`, `diff`, `force`: see [Common parameters](#common-parameters)

## `doctor`

Finds the language tools of a project, runs its type checks, linters and builds, and reports what is missing or failed. No other tool runs programs.

- `directory`: the default is the project root
- `languages`: list of languages. The default is every language found in the directory

## `get_features`

Returns the languages, packages, support tiers, install commands and generators of this version. It has no parameters.
