# Spikard Codegen Workflows

The `testing_data/` paths exist in a Spikard repository checkout. Elsewhere, use your own schema files.

Generation runs no language toolchain. Call `spikard doctor` for the type checks and linters of the project.

## OpenAPI

REST handler scaffolding and models.

```bash
spikard generate openapi testing_data/schemas/todo-api.openapi.yaml --lang python
spikard generate openapi testing_data/schemas/todo-api.openapi.yaml --lang typescript --dto zod --out src/api
```

Edit only the handler file (`handlers.*`, in PHP `Handlers.php`): later runs replace the other files and keep that one. After a change to the specification, generate again and add the handlers that the type checker reports as missing. `--check` exits with 4 if the files are stale, and `--diff` prints the changes.

## AsyncAPI

SSE or WebSocket handlers.

```bash
spikard validate asyncapi testing_data/schemas/chat-service.asyncapi.yaml
spikard generate asyncapi testing_data/schemas/chat-service.asyncapi.yaml --lang ruby --out generated
```

## OpenRPC / JSON-RPC

JSON-RPC 2.0 handlers from an OpenRPC 1.3 document.

```bash
spikard generate jsonrpc testing_data/openrpc_schemas/calculator.json --lang python --out generated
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
spikard generate graphql blog.graphql --lang rust --target all --out generated
```

## Protobuf

Messages and gRPC services.

```bash
spikard generate protobuf testing_data/schemas/user-service.proto --lang php --out src
spikard generate protobuf testing_data/schemas/user-service.proto --lang python --include testing_data/schemas --out generated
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
spikard generate sql queries --schema schema.sql --lang python --out generated
```

The output is route metadata and an OpenAPI 3.1 document. It contains no handler code: you write the handler and the database access. Pass `--dialect` when the SQL is not PostgreSQL, and `--strict` to reject types that would otherwise become any-JSON.
