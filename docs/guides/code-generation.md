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
| AsyncAPI 3.0, JSON or YAML                 | `asyncapi` | Not for PHP and Elixir                 |
| OpenRPC 1.3, JSON or YAML                  | `jsonrpc`  | Preview for PHP and Elixir             |
| GraphQL SDL, or introspection JSON         | `graphql`  | Preview for every language             |
| Protobuf, `proto3` only                    | `protobuf` | Preview for every language             |
| SQL queries with `@http` annotations       | `sql`      | Preview for every language, see [SQL-to-HTTP Codegen](sql-codegen.md) |

### Output by input and language

The names in this table are those of `spikard features --format json`. An entry says that a generator exists, not that its output runs: see [Generated code that does not run](#generated-code-that-does-not-run).

| Input    | Python, TypeScript, Rust              | Ruby                                              | PHP, Elixir                         |
| -------- | ------------------------------------- | ------------------------------------------------- | ----------------------------------- |
| OpenAPI  | `types`, `handlers`                   | `types`, `handlers`                               | `types`, `handlers`                 |
| AsyncAPI | `types`, `handlers`, `fixtures`       | `types`, `handlers`, `fixtures`                   | `fixtures`                          |
| OpenRPC  | `types`, `handlers`                   | `types`, `handlers`                               | `handlers`                          |
| GraphQL  | `types`, `resolvers`, `schema`        | `types`, `resolvers`, `schema`, `type-signatures` | `types`, `resolvers`, `schema`      |
| Protobuf | `messages`, `services`                | `messages`, `services`                            | `messages`, `services`              |
| SQL      | `routes`, `openapi-spec`, `sidecar`   | `routes`, `openapi-spec`, `sidecar`               | `routes`, `openapi-spec`, `sidecar` |

- `handlers`, `resolvers` and `services` are stubs that you implement. Until you do, they raise or return an error, with two exceptions: the Elixir stubs for OpenAPI and GraphQL can return placeholder values, and the Rust stubs for AsyncAPI send nothing.
- For Rust, Python, TypeScript and Ruby, `openapi` also writes a typed client and tests, and `asyncapi` writes tests.
- `fixtures` come from `spikard testing asyncapi fixtures`, not from `spikard generate`.
- `type-signatures` are RBS files, which only the GraphQL generator writes.
- `routes`, `openapi-spec` and `sidecar` are JSON documents. `sql` writes no source code in any language.

## Generated code that does not run

The generators below import names that the published packages do not export, so their output fails to load or to run. `spikard generate` does not catch this, because it never loads the packages.

Of the entries in this table, the OpenAPI and OpenRPC output for TypeScript is the exception: only the type declarations of `@spikard/node` lack the names, so the code runs but does not type-check.

| Language   | Protocol                  | Missing names in the generated code                                                                             |
| ---------- | ------------------------- | --------------------------------------------------------------------------------------------------------------- |
| Python     | AsyncAPI                  | `WebSocket` and `SseContext`, `App.websocket` and `App.sse`, and `from_app`, `websocket` and `sse` of `TestClient` |
| TypeScript | OpenAPI                   | The types `TypedRequest` and `TypedResponse`, and the route methods of `App`, such as `App.get`                 |
| TypeScript | OpenRPC                   | `App.post`                                                                                                      |
| TypeScript | AsyncAPI                  | `WebSocketConnection` and `SseContext`, `App.websocket` and `App.sse`, and `fromApp`, `websocket` and `sse` of `TestClient` |
| Ruby       | AsyncAPI                  | `App#websocket` and `App#sse`, and `from_app`, `websocket` and `sse` of `TestClient`                            |
| Elixir     | OpenAPI, GraphQL          | `Spikard.Router`                                                                                                |
| Elixir     | Protobuf                  | `Spikard.Grpc`                                                                                                  |

Changing the import line is not enough for these. Copy the generated models into your own module, and write the handlers against the API that the package exports, as [the integration example](#integration-example) does.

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
- **PHP**: the command also reports a reference that it cannot resolve, properties that a class cannot hold and an `allOf` whose members are not all objects. The controllers carry the `Route` attribute of `symfony/routing` 6.4 and later. Spikard does not read it, and a Symfony application needs argument resolvers of your own for bodies, headers, cookies and query parameters.
- **Elixir**: the parameter schema holds single values and lists from a repeated query parameter, with one entry for each name. The command reports every other parameter. The handler still reads its raw value, unless the parameter is a reference to something that is not a component.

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

A channel without operations carries its messages in both directions. The generated `Handlers` trait creates one
handler for each connection of the channel:

```rust
type ChatConnection: ChatHandler;

fn chat(
    &self,
    context: WebSocketContext,
) -> impl Future<Output = Result<Self::ChatConnection, HandlerError>> + Send;
```

`context.request()` has the path parameters, the query, the headers, the cookies and the claims of the request. An error
refuses the client with that response. The handler is a value of its own, so its fields are the state of the connection.
`ChatHandler` gets each message of the client and returns the answer. Its `WebSocketSender` sends at any time, also from
`on_open` before the client sends something, or from a task that holds a clone:

```rust
fn on_message(
    &mut self,
    socket: &WebSocketSender,
    message: Value,
) -> impl Future<Output = Option<ChatMessage>> + Send;
```

The runtime checks messages in both directions against the schemas. The parameters of the address are not checked. No
code is generated for a channel that has security requirements, or for a WebSocket channel on which the application only
sends. A warning says so.

### Channels That Share an Address

The names of parameters do not distinguish addresses: `/rooms/{id}` and `/rooms/{name}` are the same. In every language:

- When no code can be generated for one of the channels with an address, none of them gets code.
- When the security requirements of the channels differ, none of them gets code either.
- Otherwise the first channel gets the code and the others get none.

Each channel without code has its own warning with all the reasons. Security requirements are compared separately for
receiving and for sending.

Different addresses can also fit the same request, such as `/rooms/{id}` and `/rooms/public`. In every language, such
channels get code as usual. When their security requirements differ, each of them has a warning that names the other one,
unless neither gets code. A channel without code because an earlier channel has the same address is left out of these
warnings: the earlier channel stands for it.

Rust has one exception: a channel without security requirements gets no code when its address overlaps that of a channel
that has them, because its handler would also get requests for that channel. Each of the two has a warning that names the
other one. The other channels with the same address as the refused one get no code either.

### Server-Sent Events Example

```bash
spikard generate asyncapi events-stream.asyncapi.yaml --lang rust --output ./src/events
```

For a channel of server-sent events, `Handlers` creates a handler for each client from an `SseContext`, so every client
gets all events of its own handler. `next_event` returns the next event, or `None` to end the stream. A browser then
connects again and sends the ID of its last event, which `context.last_event_id()` returns. Implement `event_id` to give
your events IDs. See the [Rust SSE API](../playbooks/streaming.md).

### Fixtures

`spikard testing asyncapi fixtures` writes test fixtures from the message schemas:

```bash
spikard testing asyncapi fixtures chat-service.asyncapi.yaml --output ./testing_data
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

For Python, `types` writes a `msgspec` struct for each object and input type, an enum for each GraphQL enum, and a type alias for each scalar, union and interface. The alias of an interface is the union of the object types that implement it; an interface that no object type implements is a struct. `resolvers` writes one `resolve_<field>` function for each query and mutation field, and each raises `NotImplementedError` until you implement it. A field name that more than one root type has gets the operation in the function name, for example `resolve_query_user` and `resolve_mutation_user`. `schema` writes the schema text and an executable schema for `ariadne`, which you install yourself.

For Ruby, the output needs the `graphql` gem, which you install yourself. `types` writes the module `Types`, `resolvers` writes `QueryType`, `MutationType` and `SubscriptionType` with their fields and one method for each field, and `schema` writes `AppSchema`. Load the files in that order. A field that has the name of a built-in method gets an underscore in the name of its method, for example `hash_`. If a field returns a union or an interface, define `AppSchema.resolve_type` yourself. A schema with subscriptions also needs a subscription backend, which you add yourself with `AppSchema.use(...)`.

The Elixir router runs one root field per request and takes its arguments from variables. It answers with an error for more than one root field, a fragment or a directive at the root, an argument that is not a variable, and a default value for a variable. It returns the whole result of the resolver, without applying the selection.

With the target `all`, everything is in one file. With the other targets, some files [import from each other](#other-protocols).

### Scalars and defaults

The schema text that the generator writes declares every scalar that your schema declares, also `DateTime`, `Date`, `Time`, `JSON` and `Upload`.

For Rust, the generated schema has the default values of arguments and input fields. A default of an input object or of a custom scalar is left out, and a comment in the code names it.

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

The data of a `-32602` error is an RFC 9457 problem document with `type`, `title`, `status`, `detail` and the `code` `validation_error`, in every language. When the params fail the schema, `detail` has the message of the validation library, so the wording depends on the language. PHP and Elixir name the missing param. It has no `errors` array, unlike the problem document for an HTTP request that fails validation. Your own errors carry the data that you give them, and the other errors carry none.

Malformed JSON departs from JSON-RPC 2.0. For a body sent as `application/json`, the Spikard server answers with HTTP 400 and a problem document before the dispatcher runs, not with the error `-32700`. Only the Rust application answers with `-32700`, and only for a body without a JSON content type.

The application does not register the methods with the JSON-RPC router of the Spikard server, so the server neither lists them nor describes them in an OpenRPC document.

PHP and Elixir are previews. They get a dispatcher that takes decoded JSON and returns the answer, and that checks only whether required params are there. Call it from a route of your own.

## Protobuf/gRPC Code Generation

Generate message types and service stubs from a `.proto` file. This generator is a preview.

### What it does not do

- **No server**: no Spikard package can serve the generated services yet.
- **No wire format**: the generated messages have no code that reads or writes the Protobuf binary format. Use `protoc` or `buf` for messages that you send.
- **Partial streaming**: streaming methods are stubs, and their signatures differ by language, see [Streaming methods](#streaming-methods).
- **No check of a `oneof`**: each member becomes an optional field, and the code does not check that at most one is set.

[Protobuf/gRPC](protobuf-grpc.md#imports) describes imports, maps, `oneof` groups, nested types and the `google/protobuf` types.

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
| `optional T`, a member of a `oneof`        | `T \| None` | `T \| null`            | `T?`       | `?T`     | `Option<T>` | `T \| nil`   |

The Ruby types are comments, not checks.

A singular message field can always be absent, also without `optional`. It is an `Option<T>` in Rust, or an `Option<Box<T>>` if the message can contain itself, an optional property of type `T | null` in TypeScript, `?T` in PHP and `T | nil` in Elixir.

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

No package serves the generated service classes. A Rust application can serve gRPC methods through the `GrpcHandler` trait, a
preview in the Rust crates only: see [Getting Started with gRPC](grpc-getting-started.md#4-serve-the-methods-from-rust).

## Output organization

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

### AsyncAPI and OpenRPC

`--output` names a directory too, with the same owners. [AsyncAPI](#asyncapi-code-generation) gets the models, the routes, the tests and your handlers. [OpenRPC](#openrpc-code-generation) gets no client and no tests.

### Other protocols

`graphql` and `protobuf` write one source file per run. `--output` names that file, not a directory; missing directories above it are created. `graphql` with `--lang ruby` also writes an `.rbs` file beside it for the targets `all`, `types` and `schema`.

| Command    | Without `--output`                             |
| ---------- | ---------------------------------------------- |
| `openapi`  | prints a sketch of the code, and writes nothing |
| `jsonrpc`  | writes a directory, `rpc/`                     |
| `graphql`  | writes `generated.<extension>`                 |
| `asyncapi` | fails, the option is required                  |
| `protobuf` | fails, the option is required                  |
| `sql`      | writes three JSON files to `generated/`        |
| `php-dto`  | writes PHP classes to `src/Generated/`         |

The extensions are `py`, `ts`, `rs`, `rb`, `php` and `ex`. For `openapi`, `asyncapi`, `jsonrpc`, `sql` and `php-dto`, `--output` is a directory.

Relative paths start at the project root: the closest directory with a `spikard.toml`, else the working directory. `--root` sets another one. Paths outside the root are refused.

To split the output of `graphql` or `protobuf`, run the command once for each file:

```bash
spikard generate graphql schema.graphql --lang python --target types --output ./generated/types.py
spikard generate graphql schema.graphql --lang python --target resolvers --output ./generated/resolvers.py
```

Some outputs import from the others, so the files need these names:

| Command    | Language   | `--target`                     | Imports from                       |
| ---------- | ---------- | ------------------------------ | ---------------------------------- |
| `graphql`  | Python     | `resolvers`                    | `.types`                           |
| `graphql`  | TypeScript | `resolvers`                    | `./types.js`                       |
| `graphql`  | Rust       | `types`, `resolvers`, `schema` | `super::types`, `super::resolvers` |
| `protobuf` | Rust       | `services`                     | `super::messages`                  |
| `protobuf` | TypeScript | `services`                     | `./messages.js`                    |

The other languages write no such import.

### Existing files

A header in each file says who owns it:

| File                                     | Header                    | On the next run                                  |
| ---------------------------------------- | ------------------------- | ------------------------------------------------ |
| Output of `openapi`, `asyncapi` and `jsonrpc` except the handler file, `graphql`, `protobuf` | `DO NOT EDIT`, with the name of the schema | replaced |
| The handler file of `openapi`, `asyncapi` and `jsonrpc` | `Handler skeleton`        | left as it is, with a warning                    |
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
  -o, --output <OUTPUT>  File or directory to write, see "Output organization"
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
      --dto <DTO>        How models are declared, see below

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

# Rust module from an AsyncAPI document
spikard generate asyncapi events.yaml --lang rust --output ./src/events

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

For `graphql` and `protobuf`, `--output` is a file path: write `--output ./generated/api.py`, not `--output ./generated`.

### An existing file would be overwritten

```text
error: an existing file was not generated by spikard and would be overwritten: /app/handlers.py
```

The file has no Spikard header. Write to another path, or pass `--force` to lose its content.

### The AsyncAPI protocol is not supported

The error names the channel and the protocol. The servers of a channel have to use `ws` or `wss` for WebSocket, or `http` or `https` for SSE. All servers of one channel need the same transport.

### A Protobuf schema does not compile

```text
Failed to compile the proto schema: job.proto:6:3: name 'google.protobuf.Timestamp' is not defined
```

Import the file that declares the type, here `google/protobuf/timestamp.proto`. The `google/protobuf` files need no `--include`.

```text
Failed to compile the proto schema: user_service.proto:3:1: import 'common/types.proto' not found
```

An import is searched next to the schema and in each `--include` directory. A path in an import cannot contain `..`.

### The generated module does not import

See [Generated code that does not run](#generated-code-that-does-not-run).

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
    ├── client.py         # Replaced by every run
    ├── test_operations.py # Replaced by every run
    └── handlers.py       # Yours: Spikard creates it once
```

```bash
# 1. Regenerate after a change to the schema
spikard generate openapi schemas/api.yaml --lang python --output api

# 2. Run the checks of your project
spikard doctor --lang python
pytest api/

# 3. Commit the schema and the output together
git add schemas/api.yaml api/
```

Commit the generated files, so that a review shows what a schema change does to it and CI can run `--check`.

## Conclusion

Spikard's code generator transforms schemas into typed models and handler skeletons across six languages. Check [which generators write code that does not run](#generated-code-that-does-not-run) before you build on the output, and run your own type checker and tests on it.

For more details, see:

- [ADR 0032: Code generation design for 1.0.0](../adr/0032-rebuild-code-generation-on-a-shared-ir-with-a-regeneration-contract.md)
- [ADR 0010: Protobuf/gRPC Code Generation](../adr/0010-protobuf-grpc-code-generation.md)
- [CLI Usage](../cli/usage.md)
- [Configuration Guide](configuration.md)
- [Testing Guide](testing.md)
