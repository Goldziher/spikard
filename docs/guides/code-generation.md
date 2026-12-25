# Code Generation Guide

Spikard's code generator transforms API schemas into typed models and handler skeletons for Python, TypeScript, Rust, Ruby, PHP, and Elixir. Several generators write code that the current packages cannot run: read [Generated code that does not run](#generated-code-that-does-not-run) first.

This guide covers the complete workflow: from schema to generated code to validation.

## Table of Contents

1. [Overview and Workflow](#overview-and-workflow)
2. [Generated code that does not run](#generated-code-that-does-not-run)
3. [OpenAPI Code Generation](#openapi-code-generation)
4. [AsyncAPI Code Generation](#asyncapi-code-generation)
5. [GraphQL Code Generation](#graphql-code-generation)
6. [OpenRPC Code Generation](#openrpc-code-generation)
7. [Protobuf/gRPC Code Generation](#protobufgrpc-code-generation)
8. [Output Organization](#output-organization)
9. [Quality Validation](#quality-validation)
10. [CLI Options Reference](#cli-options-reference)
11. [Troubleshooting](#troubleshooting)

## Overview and Workflow

The `spikard generate` command is the entry point for all code generation. It follows a consistent pattern across all protocols:

```text
spikard generate <protocol> <schema-path> --lang <language> [options]
```

### Generation Workflow

```text
Schema File
    ↓
Parse & Validate Schema
    ↓
Generate Types/DTOs
    ↓
Generate Handlers/Resolvers
    ↓
Format Code (language-specific)
    ↓
Validate Quality (pyrefly/tsc/steep/phpstan/clippy)
    ↓
Output Files
```

### Supported Protocols

- **OpenAPI 3.0 and 3.1**: REST APIs with request/response validation
- **AsyncAPI 3.0**: WebSocket and Server-Sent Events
- **GraphQL** (preview): Schema-first GraphQL APIs with resolvers
- **OpenRPC**: JSON-RPC 2.0 APIs
- **Protobuf**: gRPC services with binary serialization

### Supported Languages

The generators support these six target languages, except that AsyncAPI has no PHP and Elixir output:

- **Python**: Type hints (3.11+), dataclasses, pyrefly strict compatible
- **TypeScript**: Strict mode, interfaces, biome/eslint compatible
- **Rust**: Strongly-typed structs, cargo clippy clean
- **Ruby**: RBS signatures, steep type checking
- **PHP**: 8.2+, strict types, phpstan level max. A preview for OpenAPI, and nothing for AsyncAPI. The preview for OpenRPC is only a dispatcher without typed params, which phpstan level max reports
- **Elixir**: formatter-clean modules and router scaffolding. A preview for OpenAPI, and nothing for AsyncAPI. The preview for OpenRPC is only a dispatcher without typed params, which may need `mix format`

## Generated code that does not run

The generators below import names that the published packages do not export, so their output fails to load or to run. The checks that run during generation do not catch this, because they never load the real packages.

The OpenAPI output for TypeScript is the exception: the missing names are types only, so the code runs but does not type-check.

| Language   | Protocol                  | Missing names in the generated code                                                                             |
| ---------- | ------------------------- | --------------------------------------------------------------------------------------------------------------- |
| Python     | AsyncAPI                  | `WebSocket` and `SseContext`, `App.websocket` and `App.sse`, and `from_app`, `websocket` and `sse` of `TestClient` |
| TypeScript | OpenAPI                   | `TypedRequest` and `TypedResponse`, which the type declarations of `@spikard/node` do not export                |
| TypeScript | AsyncAPI                  | `WebSocketConnection` and `SseContext`, `App.websocket` and `App.sse`, and `fromApp`, `websocket` and `sse` of `TestClient` |
| Ruby       | AsyncAPI                  | `App#websocket` and `App#sse`, and `from_app`, `websocket` and `sse` of `TestClient`                            |
| Elixir     | OpenAPI, GraphQL          | `Spikard.Router`                                                                                                |
| Elixir     | Protobuf                  | `Spikard.Grpc`                                                                                                  |

Changing the import line is not enough. Copy the generated models into your own module, and write the handlers against the API that the package exports, as [the integration example](#integration-example) does.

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
- **PHP and Elixir**: these generators are previews. They have an OpenAPI 3.0 model of their own, so they can miss the additions of 3.1. The command reports the methods and bodies they leave out, but not every schema construct. A union accepts any value, and no credentials are checked; the command reports both.

### Unions

`oneOf` and `anyOf` become a typed union in Rust, Python, TypeScript and Ruby. A variant `null` makes the type nullable instead.

- With a `discriminator`, the value of its property selects the variant. The command reports a discriminator that cannot do that, for example because a variant does not require the property.
- Without one, the first variant that accepts the value is used. `oneOf` does not check that only one variant matches.
- **Python**: `msgspec` cannot tell some unions apart. The generated `decode_union` does it, and the routes register it with `spikard.register_decoder`.

### Security

The generated routes check the `security` of each operation, or that of the document when the operation has none. `security: []` makes an operation public. This holds for Rust, Python, TypeScript and Ruby.

| Scheme                                          | Check                                                                                  |
| ----------------------------------------------- | -------------------------------------------------------------------------------------- |
| `http` with `bearer`, no `bearerFormat` or `JWT` | The runtime verifies the JWT. Roles in the requirement have to be in its `roles` claim |
| `apiKey` in a header                            | The runtime compares the header with the accepted keys                                 |
| Any other                                       | A function in your handlers                                                            |

A request without the credentials gets the status 401, and one without the roles gets 403.

For TypeScript this needs a version of `@spikard/node` whose `App` accepts the route options `jwtAuth`, `apiKeyAuth` and `authorization`. An older version does not support them and checks no credentials. The generated code does not pass the type check against such a version, so run `tsc` before you deploy.

Your handlers file reads the secrets from environment variables, named after the scheme. The application does not start when one is not set. For the schemes `bearerAuth` and `apiKey` they are:

- `BEARER_AUTH_JWT_SECRET`: the secret for HS256. Edit the handlers file to use another algorithm, an audience or an issuer.
- `API_KEY_KEYS`: the accepted keys, separated by commas

The runtime does not check OAuth 2.0, OpenID Connect, mutual TLS, HTTP Basic, another bearer format, or an API key in the query or a cookie. For each such scheme the command prints a warning, and your handlers file gets a function such as `authorize_oauth`. It returns 200 to let the request in, 401 or 403, and it answers 401 until you write it. The runtime validates the request before it calls the function, so an invalid request can get the status 422 without credentials.

The command also reports these:

- Several alternatives in `security`: the runtime accepts one of them, the first that it can check itself.
- Optional credentials, written as an empty alternative `{}`: they are not checked.
- **Python**: a credential that the runtime cannot pass to the function, such as a client certificate.

**Ruby**: the function gets `nil` in place of the request from a version of the gem that does not pass the request to a handler.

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
    # The documented status is 201: `return _answer(201, value)`.
    raise NotImplementedError("PostTodos")
```

In the files that `--output` writes, the Python and Ruby routes set the documented status themselves. A handler that returns a response object, or in Ruby a hash with `status_code`, `content` and `headers`, chooses its own. TypeScript and Rust handlers always return the status.

### Integration Example

Replace each `raise NotImplementedError` with your code, or keep the models and register your own handlers on `App`:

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

Generate handlers for WebSocket and Server-Sent Events (SSE) from AsyncAPI 3.0 specs, for Rust, Python, TypeScript and
Ruby. PHP and Elixir have no AsyncAPI generator.

`--output` is a directory. It gets the models, the routes, a file for your handlers and a test of every channel. Later
runs replace everything except the handlers. A test connects to your application and exchanges one message, so where
the application sends one, it fails until you implement the handler of its channel.

The protocol of a server decides how its channels are served: `ws` and `wss` are WebSocket, `http` and `https` are SSE.
Any other protocol fails with an error that names the channel.

Only the Rust output runs today. The Python, TypeScript and Ruby packages have no WebSocket or SSE routes, so
`spikard generate` warns about their output. See
[Generated code that does not run](#generated-code-that-does-not-run).

### WebSocket Example

```bash
spikard generate asyncapi chat-service.asyncapi.yaml --lang rust --output ./src/chat
```

**Schema: `chat-service.asyncapi.yaml`**

```yaml
asyncapi: 3.0.0
info:
  title: Chat Service
  version: 1.0.0

servers:
  production:
    host: chat.example.com
    protocol: wss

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

A channel without operations carries its messages in both directions. The generated `Handlers` trait has one method for
the channel, which gets a message of a client and returns the answer:

```rust
fn chat(&self, message: Value) -> impl Future<Output = Option<ChatMessage>> + Send;
```

The runtime checks messages in both directions against the schemas. A Rust handler sees neither the parameters of the
address nor the request. No code is generated for a channel that has security requirements or on which the application
only sends over WebSocket; a warning says so.

### Server-Sent Events Example

```bash
spikard generate asyncapi events-stream.asyncapi.yaml --lang rust --output ./src/events
```

Each method of `Handlers` returns the next event of its channel, or `None` to end the stream. All clients of a channel
share the source, so a client gets the events that no other client got. See the
[Rust SSE API](../playbooks/streaming.md).

## GraphQL Code Generation

Generate resolver stubs and type definitions from GraphQL schemas.

This generator is a preview outside the stability policy: its output and options can change in any release.

### Basic Usage

```bash
# Generate all targets (types + resolvers)
spikard generate graphql schema.graphql --lang python --target all

# Generate only types (DTOs)
spikard generate graphql schema.graphql --lang typescript --target types

# Generate only resolvers
spikard generate graphql schema.graphql --lang ruby --target resolvers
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
  createdAt: DateTime!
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

scalar DateTime
```

### Generated Output

For Python, `types` writes a `msgspec` struct for each object and input type, and an enum for each GraphQL enum. `resolvers` writes one `resolve_<field>` function for each query and mutation field, and each raises `NotImplementedError` until you implement it.

For Rust, each query, mutation and subscription resolver returns an `async_graphql::Error` with the message `not implemented` until you implement it. The client gets a GraphQL error response.

### Integration

The Python package has no API that serves generated resolvers. See [GraphQL](graphql.md) for the Rust API.

## OpenRPC Code Generation

Generate models, a dispatcher and handlers for JSON-RPC 2.0 from OpenRPC 1.3 specifications.

### Basic Usage

```bash
spikard generate jsonrpc user-api.openrpc.json --lang python --output ./src/rpc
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

`--output` names a directory, by default `rpc`. Spikard replaces the models and the dispatcher on every run. It creates the handler file once and then leaves it to you.

| Language   | Spikard replaces                        | You own        |
| ---------- | --------------------------------------- | -------------- |
| Python     | `__init__.py`, `models.py`, `routes.py` | `handlers.py`  |
| TypeScript | `models.ts`, `routes.ts`                | `handlers.ts`  |
| Rust       | `mod.rs`, `models.rs`, `routes.rs`      | `handlers.rs`  |
| Ruby       | `models.rb`, `routes.rb`                | `handlers.rb`  |
| PHP        | `Routes.php`                            | `Handlers.php` |
| Elixir     | `routes.ex`                             | `handlers.ex`  |

The handler file has one function for every method. Until you implement it, the caller gets the error `-32601` with the message `Method not implemented` and the name of the method. To answer with an error of your own, raise or return a `JsonRpcError` with a code, a message and optional data. In Elixir, return `{:error, code, message, data}`. The caller sees any other exception as `-32603`, without its message.

For Python, TypeScript, Ruby and Rust, the routes file builds an application that answers `POST /rpc`. It handles batches and notifications, takes params by name or by position as the specification allows, and refuses params that do not fit their model with `-32602`. In Rust, serde checks the types and required params, but not limits such as `minLength`; Spikard warns about this when it generates the code.

The data of a `-32602` error is an RFC 9457 problem document with `type`, `title`, `status` and `detail`, in every language. When the params fail the schema, `detail` has the message of the validation library, so the wording depends on the language. PHP and Elixir name the missing param. It has no `errors` array, unlike the problem document for an HTTP request that fails validation. Your own errors carry the data that you give them, and the other errors carry none.

Malformed JSON departs from JSON-RPC 2.0. For a body sent as `application/json`, the Spikard server answers with HTTP 400 and a problem document before the dispatcher runs, not with the error `-32700`. Only the Rust application answers with `-32700`, and only for a body without a JSON content type.

The application does not register the methods with the JSON-RPC router of the Spikard server, so the server neither lists them nor describes them in an OpenRPC document.

PHP and Elixir are previews. They get a dispatcher that takes decoded JSON and returns the answer, and that checks only whether required params are there. Call it from a route of your own.

## Protobuf/gRPC Code Generation

Generate type-safe gRPC service handlers from `.proto` files. This is the most detailed section as protobuf requires binary serialization and supports four streaming modes.

### Architecture

The protobuf generator writes message types and service skeletons:

- **No server**: No Spikard package can serve the generated services yet
- **Binary serialization**: Uses language-specific protobuf libraries
- **Four streaming modes**: Unary, server streaming, client streaming, bidirectional
- **Type safety**: Strict type mapping with proper nullability

### Basic Usage

```bash
# Generate Python protobuf code
spikard generate protobuf user.proto --lang python --output ./generated/user_pb.py

# Generate TypeScript with a custom output file
spikard generate protobuf api.proto --lang typescript --output ./src/generated/api_pb.ts

# Generate all languages
for lang in python typescript ruby php rust; do
  spikard generate protobuf schema.proto --lang $lang --output ./generated/$lang.pb
done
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

Protobuf types map to language-native types:

| Proto3 Type  | Python      | TypeScript     | Ruby         | PHP          | Rust           |
| ------------ | ----------- | -------------- | ------------ | ------------ | -------------- |
| `double`     | `float`     | `number`       | `Float`      | `float`      | `f64`          |
| `float`      | `float`     | `number`       | `Float`      | `float`      | `f32`          |
| `int32`      | `int`       | `number`       | `Integer`    | `int`        | `i32`          |
| `int64`      | `int`       | `bigint`       | `Integer`    | `int`        | `i64`          |
| `bool`       | `bool`      | `boolean`      | `Boolean`    | `bool`       | `bool`         |
| `string`     | `str`       | `string`       | `String`     | `string`     | `String`       |
| `bytes`      | `bytes`     | `Uint8Array`   | `String`     | `string`     | `Bytes`        |
| `repeated T` | `list[T]`   | `T[]`          | `Array<T>`   | `array<T>`   | `Vec<T>`       |
| `map<K,V>`   | `dict[K,V]` | `Map<K,V>`     | `Hash{K=>V}` | `array<K,V>` | `HashMap<K,V>` |
| `optional T` | `T\|None`   | `T\|undefined` | `T\|nil`     | `?T`         | `Option<T>`    |

### Generated Output

- **Python**: message classes, enums, and a `<Service>Servicer` class whose methods raise `NotImplementedError`
- **TypeScript**: message interfaces, enums, and a `<Service>Service` class whose methods throw an error
- **Rust**: message structs, enums, and service traits in the style of `tonic`

### Integration

No package exports a way to register a gRPC service, so nothing serves the generated service classes yet. See
[Getting Started with gRPC](grpc-getting-started.md).

## Output Organization

### OpenAPI

`--output` names a directory. The files in it have two owners: Spikard replaces its own files on every run, and it creates the handler file once and then leaves it to you.

| Language   | Spikard replaces                      | You own        | A missing handler                                      |
| ---------- | ------------------------------------- | -------------- | ------------------------------------------------------ |
| Python     | `__init__.py`, `models.py`, `routes.py`, `client.py`, `test_operations.py` | `handlers.py`  | is a type error                                        |
| TypeScript | `models.ts`, `routes.ts`, `client.ts`, `operations.test.ts` | `handlers.ts`  | is a type error                                        |
| Rust       | `mod.rs`, `models.rs`, `routes.rs`, `client.rs`, `tests.rs` | `handlers.rs`  | does not compile                                       |
| Ruby       | `models.rb`, `routes.rb`, `client.rb`, `operations_spec.rb` | `handlers.rb`  | raises an `ArgumentError` when the application starts  |
| PHP        | `Models.php`, `Routes.php`            | `Handlers.php` | is a fatal error when the file loads                   |
| Elixir     | `router.ex`                           | `handlers.ex`  | is a compiler warning; use `--warnings-as-errors`      |

The routes file declares what your handlers have to provide, with one function for every operation. After you add an operation to the specification and generate again, your handler file is unchanged and the checks above point to the function to add. An operation that you remove from the specification leaves its handler behind; delete it yourself.

For Rust, Python, TypeScript and Ruby, the directory also has a typed client and one test for every operation. The tests call your application through the client and fail until you write the handlers. An operation that the client or a test cannot cover gets a warning.

Every generated file starts with a header that names Spikard and the specification and says not to edit the file. JSON has no comments, so a JSON file has the members `x-generated-by` and `x-generated-from` instead. The `handlers.json` and `openapi.json` of `generate sql` have neither; `spikard-sql.json` beside them does.

### Other protocols

AsyncAPI writes a [directory](#asyncapi-code-generation), as OpenAPI does. `--output` names one file for OpenRPC, GraphQL and Protobuf. OpenRPC handlers are in a file that you own, so a later run does not change it, also not after the specification changes. Generate to a new path and compare, or pass `--force` to replace your file.

### Check for stale output

`--check` compares the files with what a run would write, and writes nothing. It exits with 0 if they are up to date and with 4 if they are not, and lists the stale files. Use it in CI:

```bash
spikard generate openapi openapi.yaml --lang python --output src/api --check
```

`--diff` prints the difference, which `patch` applies in the project root:

```bash
spikard generate openapi openapi.yaml --lang python --output src/api --diff > api.patch
patch -p1 < api.patch
```

Your own handler file is never stale. Neither option reports files that an earlier run wrote and this run no longer does.

The same version of Spikard writes the same bytes for the same input and options on Linux, macOS and Windows, with `\n` as the line ending.

## Quality Validation

During generation, Spikard runs quality tools on the generated code, but does not load the real Spikard packages. Run the tools again in your project, where the packages are installed:

### Python

```bash
# Type checking (strictest mode)
pyrefly check generated/

# Linting
ruff check generated/

# Format checking
ruff format --check generated/
```

**Common Issues:**

- Missing type hints → Add explicit return types
- `Optional` not imported → Generator adds automatically
- Mutable default arguments → Use `field(default_factory=list)`

### TypeScript

```bash
# Type checking
tsc --noEmit

# Linting and formatting
biome check src/generated/

# Alternative: ESLint
eslint src/generated/
```

**Common Issues:**

- `any` types → Generator uses strict types
- Missing null checks → Uses `T | undefined` for optionals
- Unused imports → Generator only imports what's needed

### Ruby

```bash
# Syntax check
ruby -c lib/generated/handlers.rb

# Type checking
steep check

# Linting
rubocop lib/generated/
```

**Common Issues:**

- Type signature mismatches → Check RBS files
- Missing method definitions → Regenerate code
- Style violations → Use `rubocop -a` to auto-fix

### PHP

```bash
# Syntax check
php -l src/Generated/

# Static analysis (strictest level)
phpstan analyse --level=max src/Generated/

# Code style
php-cs-fixer fix --dry-run src/Generated/
```

**Common Issues:**

- Missing type declarations → Generator uses strict types
- Nullable type handling → Uses `?Type` syntax
- PSR-12 violations → Generator follows PSR-12

### Rust

```bash
# Compile check
cargo check

# Linting (all warnings as errors)
cargo clippy -- -D warnings

# Format checking
cargo fmt -- --check
```

**Common Issues:**

- Unused variables → Prefix with `_` or remove
- Missing trait bounds → Generator adds required bounds
- Lifetime issues → Generator uses appropriate lifetimes

### Manual Quality Check

```bash
# Generate to a directory
spikard generate openapi schema.yaml --lang python --output ./src/api

# Then run project tooling explicitly
python3 -m compileall ./src/api
```

## CLI Options Reference

### Common Options (All Protocols)

```text
spikard generate <protocol> <schema> [OPTIONS]

Options:
  --lang <language>          Target language (python|typescript|rust|ruby|php|elixir)
  --output <path>            Output file, or the output directory for OpenAPI and AsyncAPI
  --dry-run                  Print the plan and write nothing
  --force                    Replace files that Spikard did not generate, and your handlers
  --check                    Exit with 4 if the files are not up to date; write nothing
  --diff                     Print what a run would change; write nothing
  --help                     Show help message
```

### Protocol-Specific Options

#### OpenAPI

```text
spikard generate openapi <schema> [OPTIONS]

Additional Options:
  --dto <style>              DTO style for generated request/response models
  --strict                   Fail if the schema has a construct that the code does not carry
```

#### GraphQL (preview)

```text
spikard generate graphql <schema> [OPTIONS]

Additional Options:
  --target <types|resolvers|schema|all>   What to generate (default: all)
```

#### Protobuf

```bash
spikard generate protobuf <proto-file> [OPTIONS]

Additional Options:
  --include <path>           Add import path for dependencies
```

#### AsyncAPI

```bash
spikard generate asyncapi <schema> [OPTIONS]
```

### Examples

```bash
# Generate Python DTOs from OpenAPI (choose dto style: dataclass, msgspec, zod, etc.)
spikard generate openapi api.yaml --lang python --dto dataclass --output ./src/api

# Generate TypeScript types only from GraphQL
spikard generate graphql schema.graphql --lang typescript --target types --output ./src/graphql/types.ts

# Generate a Rust module from AsyncAPI
spikard generate asyncapi events.yaml --lang rust --output ./src/events

# Generate Rust protobuf code
spikard generate protobuf api.proto --lang rust --output ./src/generated/api.rs

# Generate protobuf code with imported local dependencies
spikard generate protobuf api.proto --lang python --include ./protos --output ./generated/api_pb.py
```

## Troubleshooting

### Common Issues

#### 1. Schema Parsing Errors

**Problem:**

```text
Error: Failed to parse OpenAPI schema: Invalid reference #/components/schemas/User
```

**Solution:**

- Validate schema with online tools (swagger.io, asyncapi.com)
- Check that all `$ref` paths exist
- Ensure schema version matches (OpenAPI 3.0 or 3.1, AsyncAPI 3.0)
- Use absolute references within the same file

#### 2. Type Mapping Issues

**Problem:**

```text
Error: Cannot map protobuf type 'google.protobuf.Timestamp' to Python
```

**Solution:**

- Import well-known types in proto file:

  ```protobuf
  import "google/protobuf/timestamp.proto";
  ```

- Use built-in proto3 types when possible
- Check generator supports the proto type

#### 3. Generated Code Validation Failures

**Problem:**

```text
generated/handlers.py:15: error: Missing return statement
```

**Solution:**

- Review generated code for TODOs
- Implement required handler logic
- Run the relevant language toolchain directly against the generated file
- Fix type hints if needed

#### 4. Import Errors

**Problem:**

```text
ImportError: cannot import name 'User' from 'generated.types'
```

**Solution:**

- Check generated files exist at expected paths
- Verify `__init__.py` files exist (Python)
- Check module exports (TypeScript/JavaScript)
- Regenerate code if structure changed

#### 5. Protobuf Compilation Errors

**Problem:**

```text
Error: user_service.proto:5:10: "User" is not defined
```

**Solution:**

- Define messages before using them
- Check package names match
- Add import statements for external protos:

  ```protobuf
  import "common/types.proto";
  ```

- Use `--include` flag for import paths:

  ```bash
  spikard generate protobuf api.proto --include ./protos --output ./generated/api_pb.py
  ```

#### 6. Streaming Type Errors

**Problem:**

```text
Type 'AsyncGenerator<User>' is not assignable to type 'Promise<User[]>'
```

**Solution:**

- Server streaming returns `AsyncGenerator` not `Promise`
- Update handler signature:

  ```typescript
  async function* listUsers(): AsyncGenerator<User>
  ```

- For client code, collect stream:

  ```typescript
  const users: User[] = [];
  for await (const user of stream) {
    users.push(user);
  }
  ```

#### 7. Output Path Issues

**Problem:**

```text
Error: Permission denied: ./generated/handlers.py
```

**Solution:**

- Check write permissions on the parent directory
- Pass a directory for OpenAPI and a file for the other protocols
- Avoid writing to system directories

### Debugging Tips

1. **Enable verbose output:**

   ```bash
   RUST_LOG=debug spikard generate openapi api.yaml --lang python
   ```

2. **Validate schema separately:**

   ```bash
   # OpenAPI
   pnpm dlx @apidevtools/swagger-cli validate openapi.yaml

   # AsyncAPI
   pnpm dlx @asyncapi/cli validate asyncapi.yaml
   ```

3. **Print the code for inspection:**

   ```bash
   spikard generate openapi api.yaml --lang python
   ```

4. **Check generator version:**

   ```bash
   spikard --version
   ```

5. **Use example schemas:**

   ```bash
   # Test with known-good schema
   spikard generate openapi testing_data/schemas/todo-api.openapi.yaml --lang python
   ```

### Getting Help

- **Documentation**: <https://github.com/Goldziher/spikard/docs>
- **Examples**: See `testing_data/schemas/` directory
- **Issues**: <https://github.com/Goldziher/spikard/issues>
- **ADRs**: `docs/adr/0004-code-generation.md`, `docs/adr/0010-protobuf-grpc-code-generation.md`

## Best Practices

### Schema Design

1. **Use descriptive names**: `CreateUserRequest` not `UserInput`
2. **Add descriptions**: Generates better docstrings
3. **Version your schemas**: Include version in filename and package
4. **Keep schemas flat**: Avoid deep nesting (max 3 levels)
5. **Use standard formats**: `uuid`, `email`, `date-time`, `uri`

### Code Generation

1. **Version control generated code**: Helps track schema changes
2. **Regenerate on schema changes**: Commit the result with the schema
3. **Don't edit generated files**: The next run replaces them; edit the handler file
4. **Run `--check` in CI**: It fails when the generated files do not match the specification
5. **Test generated code**: Write integration tests

### Project Organization

```text
my-api/
├── schemas/              # API schemas (version controlled)
│   ├── openapi.yaml
│   └── user.proto
├── api/                  # Output of generate openapi (version controlled)
│   ├── __init__.py
│   ├── models.py
│   ├── routes.py
│   └── handlers.py       # Yours: Spikard creates it once
├── tests/
│   ├── test_generated.py
│   └── test_handlers.py
└── app.py                # Main application
```

### Workflow

```bash
# 1. Edit schema
vim schemas/api.yaml

# 2. Regenerate code
spikard generate openapi schemas/api.yaml --lang python --output api

# 3. Run quality checks
pyrefly check api/
pytest tests/

# 4. Implement custom logic
vim api/handlers.py

# 5. Test integration
pytest tests/test_handlers.py

# 6. Commit changes
git add schemas/ api/ tests/
git commit -m "feat: add user endpoints"
```

## Conclusion

Spikard's code generator transforms schemas into typed models and handler skeletons across six languages. Check [which generators write code that does not run](#generated-code-that-does-not-run) before you build on the output, and run your own type checker and tests on it.

For more details, see:

- [ADR 0004: Code Generation Architecture](../adr/0004-code-generation.md)
- [ADR 0010: Protobuf/gRPC Code Generation](../adr/0010-protobuf-grpc-code-generation.md)
- [Configuration Guide](configuration.md)
- [Testing Guide](testing.md)
