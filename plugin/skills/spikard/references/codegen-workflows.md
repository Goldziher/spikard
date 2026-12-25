<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:da3a9f49fb6b9e3a62ba671ae4506ddac4473ee4407957250f090ea164cbb073
Source-Hash: blake3:0127dc00e3a78548916eb660101c37a3c7577b17227783fa947ec8a055142858
Schema-Version: v1
-->

# Spikard Codegen Workflows

The `testing_data/` paths exist in a Spikard repository checkout. Elsewhere, use your own schema files.

## Tools the check needs

`generate openapi`, `asyncapi`, `jsonrpc`, `graphql` and `protobuf` run these before they write a file:

| Language | Tools |
| --- | --- |
| Python | `python3`, `uv`, `poly` |
| TypeScript | `pnpm`, with `typescript` installed in the working directory |
| Rust | `cargo` with clippy |
| Ruby | `ruby`, `bundle` with steep and RuboCop |
| PHP | `php`, `composer` with PHPStan |
| Elixir | `mix` |

## OpenAPI

REST handler scaffolding and models.

```bash
spikard generate openapi testing_data/schemas/todo-api.openapi.yaml --lang python
spikard generate openapi testing_data/schemas/todo-api.openapi.yaml --lang typescript --dto zod --output app.ts
```

## AsyncAPI

SSE or WebSocket handlers, fixtures and test apps.

```bash
spikard validate-asyncapi testing_data/schemas/chat-service.asyncapi.yaml
spikard generate asyncapi testing_data/schemas/chat-service.asyncapi.yaml --lang ruby --output app.rb
spikard testing asyncapi fixtures testing_data/schemas/chat-service.asyncapi.yaml --output generated_fixtures
spikard testing asyncapi test-app testing_data/schemas/chat-service.asyncapi.yaml --lang python --output app.py
```

## OpenRPC / JSON-RPC

JSON-RPC 2.0 handlers from an OpenRPC 1.3 document.

```bash
spikard generate jsonrpc testing_data/openrpc_schemas/calculator.json --lang python --output handlers.py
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

## SQL-to-HTTP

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

The output is route metadata and an OpenAPI 3.1 document. It contains no handler code: you write the handler and the database access. Pass `--dialect` when the SQL is not PostgreSQL, and `--strict` to reject types that would otherwise become any-JSON.
