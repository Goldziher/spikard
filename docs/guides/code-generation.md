# Code Generation Guide

Spikard's code generator transforms API schemas into typed models and handler skeletons for Python, TypeScript, Rust, Ruby, PHP, and Elixir. Several generators write code that the current packages cannot run: read [Generated code that does not run](#generated-code-that-does-not-run) first.

Spikard is experimental, and the generated code can change in any release. The PHP and Elixir generators, and everything generated from GraphQL, Protobuf and SQL, are previews: expect gaps and larger changes there.

## Table of Contents

1. [Overview and Workflow](#overview-and-workflow)
2. [Generated code that does not run](#generated-code-that-does-not-run)
3. [OpenAPI Code Generation](#openapi-code-generation)
4. [AsyncAPI Code Generation](#asyncapi-code-generation)
5. [GraphQL Code Generation](#graphql-code-generation)
6. [OpenRPC Code Generation](#openrpc-code-generation)
7. [Protobuf/gRPC Code Generation](#protobufgrpc-code-generation)
8. [Output organization](#output-organization)
9. [Checking the generated code](#checking-the-generated-code)
10. [CLI Options Reference](#cli-options-reference)
11. [Troubleshooting](#troubleshooting)

## Overview and Workflow

`spikard generate` has one subcommand for each kind of schema:

```text
spikard generate <openapi|asyncapi|jsonrpc|graphql|protobuf> <schema> --lang <language> [options]
spikard generate sql <queries> --schema <ddl> --lang <language> [options]
```

A run parses the schema, renders the code in memory, compares the result with the files on disk and then writes. It starts no other program: no formatter, linter or compiler. See [Checking the generated code](#checking-the-generated-code) for that step.

### Inputs

| Input                                      | Subcommand | Status                                 |
| ------------------------------------------ | ---------- | -------------------------------------- |
| OpenAPI 3.0 and 3.1, JSON or YAML          | `openapi`  | Preview for PHP and Elixir             |
| AsyncAPI 3.0, JSON or YAML                 | `asyncapi` | Preview for PHP and Elixir             |
| OpenRPC, JSON or YAML                      | `jsonrpc`  | Preview for PHP and Elixir             |
| GraphQL SDL, or introspection JSON         | `graphql`  | Preview for every language             |
| Protobuf, `proto3` only                    | `protobuf` | Preview for every language             |
| SQL queries with `@http` annotations       | `sql`      | Preview for every language, see [SQL-to-HTTP Codegen](sql-codegen.md) |

### Output by input and language

The names in this table are those of `spikard features --format json`. An entry says that a generator exists, not that its output runs: see [Generated code that does not run](#generated-code-that-does-not-run).

| Input    | Python, TypeScript, Rust, PHP, Elixir | Ruby                                             |
| -------- | ------------------------------------- | ------------------------------------------------ |
| OpenAPI  | `types`, `handlers`                   | `types`, `handlers`                              |
| AsyncAPI | `handlers`, `fixtures`, `test-app`    | `handlers`, `fixtures`, `test-app`               |
| OpenRPC  | `handlers`                            | `handlers`                                       |
| GraphQL  | `types`, `resolvers`, `schema`        | `types`, `resolvers`, `schema`, `type-signatures` |
| Protobuf | `messages`, `services`                | `messages`, `services`                           |
| SQL      | `routes`, `openapi-spec`, `sidecar`   | `routes`, `openapi-spec`, `sidecar`              |

- `handlers`, `resolvers` and `services` are stubs that you implement. Those for OpenAPI, GraphQL, OpenRPC and Protobuf raise or return an error until you do. There are exceptions: the Elixir stubs and the OpenRPC stubs for Python can return placeholder values such as `"TODO"`.
- The AsyncAPI `handlers` do not fail either. Most [echo messages and send placeholder events](#what-the-skeleton-does) until you replace that code.
- `spikard generate` writes no client.
- `fixtures` and `test-app` come from `spikard testing asyncapi`, not from `spikard generate`.
- `type-signatures` are RBS files, which only the GraphQL generator writes.
- `routes`, `openapi-spec` and `sidecar` are JSON documents. `sql` writes no source code in any language.

## Generated code that does not run

The generators below import names that the published packages do not export, so their output fails to load or to run. The checks that run during generation do not catch this, because they never load the real packages.

Of the entries in this table, the OpenAPI output for TypeScript is the exception: the missing names are types only, so the code runs but does not type-check.

| Language   | Protocol                  | Missing names in the generated code                                                                             |
| ---------- | ------------------------- | --------------------------------------------------------------------------------------------------------------- |
| Python     | AsyncAPI                  | `Spikard`, `websocket` and `sse` from `spikard`                                                                 |
| Python     | OpenRPC                   | `Spikard` from `spikard`. Only the example block at the end of the file uses it, so the module itself imports   |
| TypeScript | OpenAPI                   | `TypedRequest` and `TypedResponse`, which the type declarations of `@spikard/node` do not export                |
| TypeScript | AsyncAPI                  | The package `spikard`, with `RouteMetadata`, `SpikardApp` and `StreamingResponse`                               |
| Ruby       | AsyncAPI                  | `Spikard::WebSocketHandler` and `Spikard::SseEventProducer`                                                     |
| PHP        | AsyncAPI                  | `Spikard\App` and the interfaces in `Spikard\Handlers`                                                          |
| Elixir     | OpenAPI, OpenRPC, GraphQL | `Spikard.Router`                                                                                                |
| Elixir     | AsyncAPI                  | `Spikard.WebSocket` and `Spikard.Sse.Producer`                                                                  |
| Elixir     | Protobuf                  | `Spikard.Grpc`                                                                                                  |

Changing the import line is not enough for these. Copy the generated models into your own module, and write the handlers against the API that the package exports, as [the integration example](#integration-example) does.

The GraphQL output for Python and TypeScript has another problem: with the target `all` or `schema`, it fails when it is imported if the schema uses the scalar `DateTime`, `Date`, `Time`, `JSON` or `Upload`. See [Scalars in the schema text](#scalars-in-the-schema-text).

## OpenAPI Code Generation

Generate typed models and handler stubs from an OpenAPI document in JSON or YAML.

### Supported versions

Every `3.0.x` and `3.1.x` document is read. Swagger 2.0 and other versions fail with an error.

| Construct                     | 3.0                                              | 3.1                                                                          |
| ----------------------------- | ------------------------------------------------ | ---------------------------------------------------------------------------- |
| Null                          | `nullable: true`                                 | `type: "null"`, `type: [T, "null"]` and a null variant in `oneOf` or `anyOf` |
| Several types                 | `oneOf`, `anyOf`                                 | also a `type` array                                                          |
| Constants                     | `enum` with one value                            | also `const`                                                                 |
| Exclusive bounds              | boolean `exclusiveMinimum` and `exclusiveMaximum` | the numeric form                                                             |
| Binary strings                | `format: binary` and `format: byte`              | also `contentEncoding` and `contentMediaType`                                |
| Schema keywords beside `$ref` | ignored by the specification                     | annotations, bounds and `default` are applied                                |

These constructs are left out or widened to any value, and each one is reported:

- references to other documents
- callbacks, links, webhooks and XML mappings
- the schema keywords `not`, `if`, `prefixItems`, `patternProperties` and `$dynamicRef`
- `oneOf`, `anyOf` or `allOf` beside each other, and `oneOf` or `anyOf` beside `properties` or `items`

### Warnings and `--strict`

A valid document can hold something that the generated code does not carry. The command then writes the code and prints a warning with the place in the document. With `--strict` it fails and writes nothing:

```bash
spikard generate openapi openapi.yaml --lang python --strict
```

What the code enforces depends on the language:

- **Python**: `dataclass` models do not enforce limits such as `minLength`. Use `--dto msgspec` for that. The command reports the difference.
- **TypeScript**: the Node.js runtime does not check path and query parameters against the generated schemas.
- **PHP and Elixir**: these generators are previews. They have an OpenAPI 3.0 model of their own, so they can miss the additions of 3.1. The command reports the methods and bodies they leave out, but not every schema construct.

### Basic Usage

```bash
# Generate Python models, routes and handlers into a directory
spikard generate openapi openapi.yaml --lang python --output ./src/api

# Generate TypeScript
spikard generate openapi openapi.json --lang typescript --output ./src/api
```

[Output organization](#output-organization) lists the files and says which of them are yours.

### Example Schema

```yaml
# todo-api.openapi.yaml
openapi: 3.0.3
info:
  title: Todo API
  version: 1.0.0

paths:
  /todos:
    get:
      summary: List todos
      parameters:
        - name: status
          in: query
          schema:
            type: string
            enum: [pending, completed]
      responses:
        "200":
          description: Success
          content:
            application/json:
              schema:
                type: object
                properties:
                  todos:
                    type: array
                    items:
                      $ref: "#/components/schemas/Todo"

    post:
      summary: Create todo
      requestBody:
        required: true
        content:
          application/json:
            schema:
              $ref: "#/components/schemas/CreateTodoRequest"
      responses:
        "201":
          description: Created
          content:
            application/json:
              schema:
                $ref: "#/components/schemas/Todo"

components:
  schemas:
    Todo:
      type: object
      required: [id, title, status]
      properties:
        id:
          type: string
          format: uuid
        title:
          type: string
          minLength: 1
          maxLength: 200
        status:
          type: string
          enum: [pending, completed]

    CreateTodoRequest:
      type: object
      required: [title]
      properties:
        title:
          type: string
          minLength: 1
          maxLength: 200
```

### Generated Output

With `--output`, the command writes a directory of files. Without it, the command prints one sketch of the code:

```bash
spikard generate openapi todo-api.openapi.yaml --lang python
```

The sketch holds one model per schema and one stub per operation. Each stub is a placeholder for you to implement. Python models are dataclasses or `msgspec` structs, TypeScript models are Zod schemas with inferred types, Ruby models are `Dry::Struct` classes and Rust models are `serde` structs.

A name that the language reserves gets an underscore, for example `class_` in Python, or a raw identifier in Rust, for example `r#type`. The name on the wire does not change.

For the schema above, the Python handlers are:

```python
app = App()


@app.post("/todos")
async def post_todos(
    body: CreateTodoRequest,
) -> Todo:
    """Create todo"""
    # The documented status is 201.
    raise NotImplementedError
```

### Integration Example

In the output directory, implement the functions in the handler file. Later runs keep that file. You can also copy the models that you need and register your own handlers on `App`:

```python
# app.py
from dataclasses import dataclass

from spikard import App, Body

app = App()


@dataclass
class CreateTodoRequest:
    title: str


@app.get("/todos")
async def list_todos() -> dict:
    return {"todos": []}


@app.post("/todos")
async def create_todo(todo: Body[CreateTodoRequest]) -> dict:
    return {"title": todo.title, "status": "pending"}


if __name__ == "__main__":
    app.run()
```

## AsyncAPI Code Generation

Generate a handler skeleton for WebSocket or Server-Sent Events (SSE) from an AsyncAPI 3.0 document. `--lang` and `--output` are required.

The protocol comes from the first server of the document, in the order of the server names:

| `protocol` of the server                    | Result                       |
| ------------------------------------------- | ---------------------------- |
| `ws`, `wss`, `websocket` or `websockets`    | WebSocket handlers           |
| `sse` or `server-sent-events`               | SSE handlers                 |
| any other, such as `http`, `kafka` or `mqtt` | an error                     |
| no server                                   | WebSocket handlers, with a warning |

The skeleton is yours to edit: a later run leaves it as it is, see [Existing files](#existing-files).

### What the skeleton does

The skeleton does not fail where your code is missing. A server that registers it accepts connections and answers them:

- A WebSocket handler parses the message and sends it back. The PHP handler discards it instead, and the Python handler of a channel without a message schema raises `NotImplementedError`.
- An SSE producer sends a placeholder event, such as `{"message": "replace with real event"}`, or an example value of the first message.

Replace both before you deploy the skeleton. This matters most for Rust, because the skeletons for the other languages [do not run](#generated-code-that-does-not-run) with the current packages.

### WebSocket Example

```bash
spikard generate asyncapi chat-service.asyncapi.yaml --lang python --output ./generated/chat_handlers.py
```

**Schema: `chat-service.asyncapi.yaml`**

```yaml
asyncapi: 3.0.0
info:
  title: Chat Service
  version: 1.0.0

channels:
  chat:
    address: /chat/{roomId}
    messages:
      chatMessage:
        payload:
          type: object
          required: [text]
          properties:
            text:
              type: string
              maxLength: 500
            replyTo:
              type: string
              format: uuid

      chatMessageBroadcast:
        payload:
          type: object
          properties:
            messageId:
              type: string
              format: uuid
            userId:
              type: string
            text:
              type: string
            timestamp:
              type: string
              format: date-time
```

The Python package has no WebSocket handler API, so the generated Python skeleton does not run. Example
pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)).

### Server-Sent Events Example

```bash
spikard generate asyncapi events-stream.asyncapi.yaml --lang typescript --output ./src/handlers/events.ts
```

The document needs a server with `protocol: sse`. The generated TypeScript skeleton does not run, because `@spikard/node` exports no streaming response. Use the
[Rust SSE API](../playbooks/streaming.md) to serve events.

### Fixtures and test apps

`spikard testing asyncapi` writes test fixtures from the message schemas, and a test app for each language:

```bash
spikard testing asyncapi fixtures chat-service.asyncapi.yaml --output ./testing_data
spikard testing asyncapi test-app chat-service.asyncapi.yaml --lang python --output ./tests/chat_app.py
spikard testing asyncapi all chat-service.asyncapi.yaml --output ./generated
```

## GraphQL Code Generation

Generate types, resolver stubs and a schema module from a GraphQL schema. This generator is a preview.

### Basic Usage

```bash
# Generate all targets (types + resolvers)
spikard generate graphql schema.graphql --lang python --target all --output ./generated/graphql_api.py

# Generate only types (DTOs)
spikard generate graphql schema.graphql --lang typescript --target types --output ./src/generated/graphql-types.ts

# Generate only resolvers
spikard generate graphql schema.graphql --lang ruby --target resolvers --output ./lib/generated/resolvers.rb
```

### Example Schema

```graphql
# schema.graphql
type Query {
  user(id: ID!): User
  users(limit: Int = 20, offset: Int = 0): [User!]!
}

type Mutation {
  createUser(input: CreateUserInput!): User!
  updateUser(id: ID!, input: UpdateUserInput!): User
}

type User {
  id: ID!
  name: String!
  email: String!
  role: Role!
  createdAt: String!
}

enum Role {
  ADMIN
  USER
  GUEST
}

input CreateUserInput {
  name: String!
  email: String!
  role: Role = USER
}

input UpdateUserInput {
  name: String
  email: String
  role: Role
}
```

### Generated Output

For Python, `types` writes a `msgspec` struct for each object and input type, and an enum for each GraphQL enum. `resolvers` writes one `resolve_<field>` function for each query and mutation field, and each raises `NotImplementedError` until you implement it. `schema` writes the schema text and an executable schema for `ariadne`, which you install yourself.

### Scalars in the schema text

The schema text that the generator writes leaves out the declarations of the scalars `DateTime`, `Date`, `Time`, `JSON` and `Upload`, also when your schema declares them. For Python and TypeScript, the generated module builds the executable schema when it is imported. With the targets `all` and `schema`, that step then fails on the undeclared type.

Do not add the declaration to the generated file: the next run replaces it, and `--check` reports the file as stale. Generate the types and the resolvers only, each in its own file:

```bash
spikard generate graphql schema.graphql --lang python --target types --output ./generated/types.py
spikard generate graphql schema.graphql --lang python --target resolvers --output ./generated/resolvers.py
```

Then build the executable schema in a module of your own, from your own `schema.graphql`, which has the declaration.

### Integration

The Python package has no API that serves generated resolvers. See [GraphQL](graphql.md) for the Rust API.

## OpenRPC Code Generation

Generate JSON-RPC 2.0 handlers from OpenRPC specifications.

### Basic Usage

```bash
spikard generate jsonrpc user-api.openrpc.json --lang python --output ./generated/rpc_handlers.py
```

### Example Schema

```json
{
  "openrpc": "1.3.2",
  "info": {
    "title": "User Management API",
    "version": "1.0.0"
  },
  "methods": [
    {
      "name": "user.getById",
      "params": [
        {
          "name": "userId",
          "required": true,
          "schema": {
            "type": "string",
            "format": "uuid"
          }
        }
      ],
      "result": {
        "name": "user",
        "schema": {
          "type": "object",
          "properties": {
            "id": { "type": "string" },
            "name": { "type": "string" },
            "email": { "type": "string" }
          }
        }
      }
    }
  ]
}
```

### Generated Output

For TypeScript, the file holds Zod schemas, one handler stub per method, and a `handleJsonRpcCall` function that sends each request to its handler. The file does not import Spikard and starts no server: call `handleJsonRpcCall` from a route of your own.

The other languages get the same parts: parameter and result types, one stub per method and a function that dispatches a request by method name. The file is yours to edit: a later run leaves it as it is, see [Existing files](#existing-files).

## Protobuf/gRPC Code Generation

Generate message types and service stubs from a `.proto` file. This generator is a preview.

### What it does not do

- **No server**: no Spikard package can serve the generated services yet.
- **No wire format**: the generated messages have no code that reads or writes the Protobuf binary format. Use `protoc` or `buf` for messages that you send.
- **Partial streaming**: streaming methods are stubs, and their signatures differ by language, see [Streaming methods](#streaming-methods).
- **Partial syntax**: the parser reads top-level messages, enums and services. It leaves out `oneof` groups and nested messages and enums without a warning, and it does not support `map` fields.
- **No well-known types**: an import that is not found, such as `google/protobuf/timestamp.proto`, is skipped. A field with such a type refers to a name that the file does not declare.

### Basic Usage

```bash
# Generate Python protobuf code
spikard generate protobuf user.proto --lang python --output ./generated/user_pb.py

# Generate TypeScript with a custom output file
spikard generate protobuf api.proto --lang typescript --output ./src/generated/api_pb.ts

# Generate the messages without the services
spikard generate protobuf user.proto --lang rust --target messages --output ./src/generated/user.rs

# Look for imported files in another directory
spikard generate protobuf api.proto --lang python --include ./protos --output ./generated/api_pb.py
```

### Example Proto Schema

```protobuf
// user_service.proto
syntax = "proto3";

package user.v1;

service UserService {
  // Unary RPC: single request → single response
  rpc GetUser(GetUserRequest) returns (User);

  // Server streaming: single request → stream of responses
  rpc ListUsers(ListUsersRequest) returns (stream User);

  // Client streaming: stream of requests → single response
  rpc CreateUsers(stream CreateUserRequest) returns (CreateUsersResponse);

  // Bidirectional streaming: stream ↔ stream
  rpc ChatWithSupport(stream ChatMessage) returns (stream ChatMessage);
}

message GetUserRequest {
  string user_id = 1;
}

message User {
  string id = 1;
  string name = 2;
  optional string email = 3;  // proto3 optional
  Role role = 4;
  int64 created_at = 5;
}

enum Role {
  ROLE_UNSPECIFIED = 0;
  ROLE_ADMIN = 1;
  ROLE_USER = 2;
  ROLE_GUEST = 3;
}

message ListUsersRequest {
  int32 page = 1;
  int32 page_size = 2;
}

message CreateUserRequest {
  string name = 1;
  string email = 2;
  Role role = 3;
}

message CreateUsersResponse {
  repeated User users = 1;
  int32 created_count = 2;
}

message ChatMessage {
  string user_id = 1;
  string text = 2;
  int64 timestamp = 3;
}
```

### Type Mapping

| Proto3 type                                | Python      | TypeScript             | Ruby       | PHP      | Rust        | Elixir       |
| ------------------------------------------ | ----------- | ---------------------- | ---------- | -------- | ----------- | ------------ |
| `double`                                   | `float`     | `number`               | `Float`    | `float`  | `f64`       | `float()`    |
| `float`                                    | `float`     | `number`               | `Float`    | `float`  | `f32`       | `float()`    |
| `int32`, `sint32`, `sfixed32`              | `int`       | `number`               | `Integer`  | `int`    | `i32`       | `integer()`  |
| `uint32`, `fixed32`                        | `int`       | `number`               | `Integer`  | `int`    | `u32`       | `integer()`  |
| `int64`, `sint64`, `sfixed64`              | `int`       | `bigint`               | `Integer`  | `int`    | `i64`       | `integer()`  |
| `uint64`, `fixed64`                        | `int`       | `bigint`               | `Integer`  | `int`    | `u64`       | `integer()`  |
| `bool`                                     | `bool`      | `boolean`              | `Boolean`  | `bool`   | `bool`      | `boolean()`  |
| `string`                                   | `str`       | `string`               | `String`   | `string` | `String`    | `String.t()` |
| `bytes`                                    | `bytes`     | `Buffer \| Uint8Array` | `String`   | `string` | `Vec<u8>`   | `binary()`   |
| `repeated T`                               | `list[T]`   | `T[]`                  | `Array<T>` | `array`  | `Vec<T>`    | `[T]`        |
| `optional T`                               | `T \| None` | `T \| null`            | `T?`       | `?T`     | `Option<T>` | `T \| nil`   |

The Ruby types are comments, not checks.

### Generated Output

- **Python**: message classes, enums, and a `<Service>Servicer` class whose methods raise `NotImplementedError`
- **TypeScript**: message interfaces, enums, and a `<Service>Service` class whose methods throw an error
- **Ruby** and **PHP**: message classes, enums, and a service class whose methods raise or throw an error
- **Rust**: message structs, enums, and service traits in the style of `tonic`
- **Elixir**: message modules, a behaviour for each service, and a server module whose unary methods answer `:unimplemented`

### Streaming methods

A stream shows up in the signature as follows. Where a stream is missing, the stub looks like the one of a unary method.

| Language   | Request stream        | Response stream        |
| ---------- | --------------------- | ---------------------- |
| Python     | missing               | `AsyncIterator[T]`     |
| TypeScript | `AsyncIterable<T>`    | `AsyncIterable<T>`     |
| Rust       | `tonic::Streaming<T>` | an associated `Stream` type |
| Ruby       | missing               | `Enumerator<T>`, in a comment |
| PHP        | missing               | missing                |
| Elixir     | a list, only if the response is a stream too | a list or an `Enumerable` |

### Integration

No package exports a way to register a gRPC service, so nothing serves the generated service classes yet. See
[Getting Started with gRPC](grpc-getting-started.md).

## Output organization

### OpenAPI

`--output` names a directory. The files in it have two owners: Spikard replaces its own files on every run, and it creates the handler file once and then leaves it to you.

| Language   | Spikard replaces                      | You own        | A missing handler                                      |
| ---------- | ------------------------------------- | -------------- | ------------------------------------------------------ |
| Python     | `__init__.py`, `models.py`, `routes.py` | `handlers.py`  | is a type error                                        |
| TypeScript | `models.ts`, `routes.ts`              | `handlers.ts`  | is a type error                                        |
| Rust       | `mod.rs`, `models.rs`, `routes.rs`    | `handlers.rs`  | does not compile                                       |
| Ruby       | `models.rb`, `routes.rb`              | `handlers.rb`  | raises an `ArgumentError` when the application starts  |
| PHP        | `Models.php`, `Routes.php`            | `Handlers.php` | is a fatal error when the file loads                   |
| Elixir     | `router.ex`                           | `handlers.ex`  | is a compiler warning; use `--warnings-as-errors`      |

The routes file declares what your handlers have to provide, with one function for every operation. After you add an operation to the specification and generate again, your handler file is unchanged and the checks above point to the function to add. An operation that you remove from the specification leaves its handler behind; delete it yourself.

### Other protocols

`asyncapi`, `jsonrpc`, `graphql` and `protobuf` write one source file per run. `--output` names that file, not a directory; missing directories above it are created. `graphql` with `--lang ruby` also writes an `.rbs` file beside it for the targets `all`, `types` and `schema`.

| Command    | Without `--output`                             |
| ---------- | ---------------------------------------------- |
| `openapi`  | prints a sketch of the code, and writes nothing |
| `jsonrpc`  | writes `handlers.<extension>`                  |
| `graphql`  | writes `generated.<extension>`                 |
| `asyncapi` | fails, the option is required                  |
| `protobuf` | fails, the option is required                  |
| `sql`      | writes three JSON files to `generated/`        |
| `php-dto`  | writes PHP classes to `src/Generated/`         |

The extensions are `py`, `ts`, `rs`, `rb`, `php` and `ex`. For `openapi`, `sql` and `php-dto`, `--output` is a directory.

Relative paths start at the project root: the closest directory with a `spikard.toml`, else the working directory. `--root` sets another one. Paths outside the root are refused.

To split the output of `graphql` or `protobuf`, run the command once for each file:

```bash
spikard generate graphql schema.graphql --lang python --target types --output ./generated/types.py
spikard generate graphql schema.graphql --lang python --target resolvers --output ./generated/resolvers.py
```

The Python resolvers import their types from `.types`, so the first file needs that name. The other languages write no such import.

### Existing files

A header in each file says who owns it:

| File                                     | Header                    | On the next run                                  |
| ---------------------------------------- | ------------------------- | ------------------------------------------------ |
| Output of `openapi` except its handler file, `graphql`, `protobuf` | `DO NOT EDIT`, with the name of the schema | replaced |
| The handler file of `openapi`, output of `asyncapi` and `jsonrpc` | `Handler skeleton`        | left as it is, with a warning                    |
| Any other file                           | none                      | the run stops with exit code 5 and writes nothing |

`--force` replaces the file in all three cases. `--dry-run` prints what a run would do to each file.

### Keeping files up to date

`--check` compares the files with the schema and writes nothing. It exits with code 4 if a run would change a file, so it fits a CI job. `--diff` prints the changes as a patch:

```bash
spikard generate openapi openapi.yaml --lang python --output ./src/api --check
spikard generate openapi openapi.yaml --lang python --output ./src/api --diff
```

Both skip skeletons that exist, because those belong to you. The two options cannot be combined, and for `openapi` both need `--output`: the command exits with code 2 otherwise. Both exit with code 5 if a file at the path has no Spikard header, unless you pass `--force`. Neither option reports files that an earlier run wrote and this run no longer does.

## Checking the generated code

`spikard generate` does not check its output. `spikard doctor` runs the tools of your project, with your configuration and with the installed packages:

```bash
spikard doctor --dir . --lang python
```

| Language   | Checks                                                                                   |
| ---------- | ---------------------------------------------------------------------------------------- |
| Python     | parses every `.py` file, `pyrefly check`, `ruff check .`                                 |
| TypeScript | `tsc --noEmit`, if there is a `tsconfig.json`                                            |
| Rust       | `cargo check --all-targets`, `cargo clippy --all-targets -- -D warnings`                 |
| Ruby       | `bundle exec steep check`, if there is a `Steepfile`; `bundle exec rubocop`, if there is a `.rubocop.yml` |
| PHP        | `composer validate`; `phpstan analyse`, if there is a `phpstan.neon`                     |
| Elixir     | `mix compile --warnings-as-errors`, `mix format --check-formatted`                       |

A check whose tool or configuration is missing is reported as not run. The command exits with code 6 if a check fails or if none ran.

The code is not formatted for your project. Run your formatter on it or exclude the file from the format check. If you format a file that `--check` compares, `--check` reports it as stale.

## CLI Options Reference

`spikard generate <subcommand> --help` lists every option.

### Common Options

```text
  -l, --lang <LANGUAGE>  python, typescript, rust, ruby, php or elixir (default: python; asyncapi needs it)
  -o, --output <OUTPUT>  File to write, or the directory for openapi, see "Output organization"
      --dry-run          Report what would be written and write nothing
      --check            Fail with exit code 4 if a run would change a file, and write nothing
      --diff             Print what a run would change as a patch, and write nothing
      --force            Replace files that Spikard did not generate, and skeletons that exist
      --root <DIRECTORY> Project root
      --format <FORMAT>  text or json
```

Two subcommands differ in `--lang`. `sql` has only the long form and needs it: give several values, or repeat the option. `php-dto` has no language option.

### Options of One Subcommand

```text
openapi
      --dto <DTO>        How models are declared, see below
      --strict           Fail if the schema has a construct that the code does not carry

asyncapi
      --dto <DTO>        Accepts the same values, but does not change the output

graphql
      --target <TARGET>  all, types, resolvers, schema or rbs (default: all; rbs exists for Ruby only)

protobuf
      --target <TARGET>  all, messages or services (default: all)
      --include <DIR>    Additional directory for imported .proto files, repeat for multiple
```

`--dto` accepts `dataclass` and `msgspec` for Python, `zod` for TypeScript, `serde` for Rust, `dry-schema` for Ruby and `readonly-class` for PHP. Only Python has a choice; its default is `dataclass`.

The options of `sql` are in [SQL-to-HTTP Codegen](sql-codegen.md). `spikard generate php-dto` reads no schema: it writes the PHP classes `Request` and `Response`.

### Examples

```bash
# Python models as msgspec structs, which enforce limits such as minLength
spikard generate openapi api.yaml --lang python --dto msgspec --output ./src/api

# RBS signatures of a GraphQL schema
spikard generate graphql schema.graphql --lang ruby --target rbs --output ./sig/graphql.rbs

# AsyncAPI handler skeleton for Ruby
spikard generate asyncapi events.yaml --lang ruby --output ./lib/events.rb

# The plan of a run as JSON
spikard generate protobuf api.proto --lang rust --output ./src/generated/api.rs --dry-run --format json
```

## Troubleshooting

Errors go to stderr, with the causes and a hint. The exit code tells the kinds of failure apart, see [Exit Codes](../cli/usage.md#exit-codes).

### The command rejects its arguments

`generate` needs a subcommand before the schema, and the language is `typescript`, not `type-script`:

```bash
spikard generate openapi openapi.yaml --lang typescript --output ./src/api
```

### A directory is at the output path

```text
error: cannot write the file '/app/generated': a directory is there
  hint: Name a file in the directory, or another path.
```

For every protocol except OpenAPI, `--output` is a file path: write `--output ./generated/api.py`, not `--output ./generated`.

### An existing file would be overwritten

```text
error: an existing file was not generated by spikard and would be overwritten: /app/handlers.py
```

The file has no Spikard header. Write to another path, or pass `--force` to lose its content.

### The AsyncAPI protocol is not supported

```text
error: Failed to generate handlers from AsyncAPI schema
  caused by: Unsupported protocol for Python handler generation: Http
```

The first server of the document has a protocol other than WebSocket or SSE. For SSE, set `protocol: sse` on it.

### A Protobuf message has no fields

The parser leaves out `oneof` groups and nested messages. Move nested messages to the top level, and write the fields of a `oneof` as `optional` fields.

### The generated module does not import

See [Generated code that does not run](#generated-code-that-does-not-run). For an unknown type such as `DateTime` in a GraphQL module, see [Scalars in the schema text](#scalars-in-the-schema-text).

### More information about a run

- `RUST_LOG=debug` shows more diagnostics on stderr. Without it, the CLI shows messages from the level `info`.
- `spikard validate-asyncapi asyncapi.yaml` parses an AsyncAPI document and generates nothing.
- `spikard generate openapi openapi.yaml --lang python --strict` lists every construct that the Python code would not carry.
- `spikard --version` prints the version of the generator.

### Getting Help

- **Documentation**: <https://goldziher.github.io/spikard/>
- **Example schemas**: [`testing_data/schemas/`](https://github.com/Goldziher/spikard/tree/main/testing_data/schemas)
- **Issues**: <https://github.com/Goldziher/spikard/issues>

## A project with generated code

```text
my-api/
├── spikard.toml          # Marks the project root, can be empty
├── schemas/
│   └── api.yaml
└── api/                  # Output of generate openapi
    ├── __init__.py       # Replaced by every run
    ├── models.py         # Replaced by every run
    ├── routes.py         # Replaced by every run
    └── handlers.py       # Yours: Spikard creates it once
```

```bash
# 1. Regenerate after a change to the schema
spikard generate openapi schemas/api.yaml --lang python --output api

# 2. Run the checks of your project
spikard doctor --lang python
pytest tests/

# 3. Commit the schema and the output together
git add schemas/api.yaml api/
```

Commit the generated files, so that a review shows what a schema change does to it and CI can run `--check`.

## Conclusion

Spikard's code generator transforms schemas into typed models and handler skeletons across six languages. Check [which generators write code that does not run](#generated-code-that-does-not-run) before you build on the output, and run your own type checker and tests on it.

For more details, see:

- [ADR 0004: Code Generation Architecture](../adr/0004-code-generation.md)
- [ADR 0010: Protobuf/gRPC Code Generation](../adr/0010-protobuf-grpc-code-generation.md)
- [CLI Usage](../cli/usage.md)
- [Configuration Guide](configuration.md)
- [Testing Guide](testing.md)
