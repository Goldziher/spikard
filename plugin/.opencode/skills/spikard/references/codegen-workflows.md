<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:5d4e8991ee114e7b7a5048ff95381c869a4e6e616ad29931bdcbac0a6f4627da
Source-Hash: blake3:7a5f7851a1e1e076d97eddac7a5e20ec5527e9ca1eb23d4e1bf04dc0acedb51b
Schema-Version: v1
-->

# Spikard Codegen Workflows

The `testing_data/` paths exist in a Spikard repository checkout. Elsewhere, use your own schema files.

Generation runs no language toolchain. `spikard doctor` runs the type checks, linters and builds of a project and reports the tools that are missing.

## OpenAPI

REST handler scaffolding and models.

```bash
spikard generate openapi testing_data/schemas/todo-api.openapi.yaml --lang python
spikard generate openapi testing_data/schemas/todo-api.openapi.yaml --lang typescript --dto zod --output src/api
```

`--output` names a directory. Edit only the handler file in it (`handlers.*`, in PHP `Handlers.php`): later runs replace the other files and keep that one. After a change to the specification, generate again and add the handlers that the type checker reports as missing. `--check` exits with 4 if the files are stale, and `--diff` prints the changes.

## AsyncAPI

SSE or WebSocket handlers with a test of every channel, for Rust, Python, TypeScript and Ruby, and fixtures. Only the Rust output runs today: the packages of the other three languages have no WebSocket or SSE routes yet. `--output` names a directory, as for OpenAPI.

```bash
spikard validate-asyncapi testing_data/schemas/chat-service.asyncapi.yaml
spikard generate asyncapi testing_data/schemas/chat-service.asyncapi.yaml --lang rust --output src/chat
spikard testing asyncapi fixtures testing_data/schemas/chat-service.asyncapi.yaml --output generated_fixtures
```

## OpenRPC / JSON-RPC

Models, a dispatcher and handlers for JSON-RPC 2.0 from an OpenRPC 1.3 document. `--output` names a directory, as for OpenAPI. PHP and Elixir are previews without typed params.

```bash
spikard generate jsonrpc testing_data/openrpc_schemas/calculator.json --lang python --output src/rpc
```

## GraphQL

Types, resolvers or a schema from SDL or introspection JSON.

```bash
cat > blog.graphql <<'EOF'
type Post {
  id: ID!
  title: String!
}

type Query {
  post(id: ID!): Post
}
EOF
spikard generate graphql blog.graphql --lang rust --target all --output generated.rs
```

## Protobuf

Messages and gRPC services.

```bash
spikard generate protobuf testing_data/schemas/user-service.proto --lang php --output src/Proto.php
spikard generate protobuf testing_data/schemas/user-service.proto --lang python --include testing_data/schemas --output generated.py
```

## PHP DTO Helpers

Request and response helper classes for a PHP project.

```bash
spikard generate php-dto --output src/Generated
```

## SQL-to-HTTP (preview)

Name each query and give it a route with `-- @http`, then supply the schema DDL.

```bash
mkdir -p queries
cat > schema.sql <<'EOF'
CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT NOT NULL);
EOF
cat > queries/users.sql <<'EOF'
-- @name GetUser
-- @returns :one
-- @http GET /users/{id}
SELECT id, email FROM users WHERE id = $1;
EOF
spikard generate sql queries --schema schema.sql --lang python --output generated
```

This writes `handlers.json`, `openapi.json` and `spikard-sql.json`, and no handler. For handler skeletons, pass `openapi.json` to `spikard generate openapi`. You write the database access. Pass `--dialect` when the SQL is not PostgreSQL, and `--strict` to reject types that would otherwise become any-JSON.
