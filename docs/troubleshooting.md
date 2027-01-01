# Spikard Troubleshooting Guide

This page lists common problems by category, each with its error message, cause and fix.

!!! warning "Rust-only preview"
    GraphQL and gRPC are previews in the Rust crates only. No language binding has handlers for them.

## Table of Contents

1. [Schema Validation Errors](#schema-validation-errors)
2. [Code Generation Failures](#code-generation-failures)
3. [Quality Validation Failures](#quality-validation-failures)
4. [Integration Issues](#integration-issues)
5. [Runtime Errors](#runtime-errors)
6. [gRPC-Specific Issues](#grpc-specific-issues)

---

## Schema Validation Errors

### Problem 1: OpenAPI - Missing Required Field in Request Body

**Error Message:**

```json
{
  "type": "https://goldziher.github.io/spikard/errors/validation-error",
  "title": "Request Validation Failed",
  "status": 422,
  "detail": "1 validation error in request",
  "errors": [
    {
      "type": "missing",
      "loc": ["body", "username"],
      "msg": "Field required",
      "input": {}
    }
  ]
}
```

**Root Cause:**
The client is submitting a request missing a field marked as `required` in the OpenAPI schema. Spikard validates all incoming requests against the schema before they reach your handler.

**Solution:**

1. Check your OpenAPI schema definition:

```yaml
components:
  schemas:
    CreateUserRequest:
      type: object
      required:
        - username # This field is mandatory
        - email
      properties:
        username:
          type: string
        email:
          type: string
```

2. Ensure the client includes all required fields:

```typescript
// TypeScript client
const response = await fetch("/users", {
  method: "POST",
  headers: { "Content-Type": "application/json" },
  body: JSON.stringify({
    username: "johndoe", // Include required field
    email: "john@example.com",
  }),
});
```

**Prevention Tips:**

- Use OpenAPI documentation generators to share API contracts with clients
- Enable request validation in development to catch issues early
- Consider providing default values for optional fields in your schema
- Use schema examples in your OpenAPI spec to document expected inputs

---

### Problem 2: GraphQL - Invalid Query Syntax

**Error Message:**

The response has the HTTP status 200. The entry of its `errors` array has two members and no `extensions`:

- `message`: the text of the parser, which shows the line with the error.
- `locations`: a list with the `line` and `column` of the error.

**Root Cause:**
The GraphQL query, sent to a Rust service that uses `spikard-graphql`, contains syntax errors such as mismatched braces or missing colons. A field that the schema does not have gives a similar response, with the message `Unknown field`.

**Solution:**

Check for common syntax issues:

```graphql
# INCORRECT - missing closing brace
query GetUser {
  user(id: "123") {
    id
    name
    email

# CORRECT
query GetUser {
  user(id: "123") {
    id
    name
    email
  }
}
```

**Prevention Tips:**

- Use GraphQL IDE tools (GraphiQL, GraphQL Playground) with syntax highlighting
- Enable query validation in your GraphQL client
- Use typed GraphQL clients (like Apollo Client with code generation)
- Add unit tests for your GraphQL queries

---

### Problem 3: Protobuf - Message Type Not Found

**Error Message:**

```text
Error: Message type 'example.v1.UserRequest' not found in descriptor pool
```

**Root Cause:**
The protobuf message type referenced in your code doesn't exist in the compiled descriptor set, usually due to incorrect imports or package names.

**Solution:**

1. Verify your `.proto` file package and message definitions:

```protobuf
syntax = "proto3";

package example.v1;  // Package must match

message UserRequest {
  string id = 1;
  string name = 2;
}
```

2. Ensure you're importing the correct generated code:

```python
# Python
from example.v1 import user_pb2

request = user_pb2.UserRequest(id="123", name="John")
```

```typescript
// TypeScript
import { UserRequest } from "./gen/example/v1/user";

const request = UserRequest.create({ id: "123", name: "John" });
```

**Prevention Tips:**

- Use consistent package naming across all `.proto` files
- Regenerate protobuf code after schema changes
- Verify import paths match your project structure
- Use `protoc --descriptor_set_out` to debug descriptor issues

---

### Problem 4: String Length Constraint Violation

**Error Message:**

```json
{
  "type": "https://goldziher.github.io/spikard/errors/validation-error",
  "status": 422,
  "errors": [
    {
      "type": "string_too_short",
      "loc": ["body", "password"],
      "msg": "String should have at least 8 characters",
      "ctx": { "min_length": 8 }
    }
  ]
}
```

**Root Cause:**
Input string doesn't meet the minimum or maximum length constraints defined in the schema.

**Solution:**

1. Check schema constraints:

```yaml
# OpenAPI
password:
  type: string
  minLength: 8
  maxLength: 128
```

2. Validate input before submission:

```python
# Python
def validate_password(password: str) -> bool:
    if len(password) < 8:
        raise ValueError("Password must be at least 8 characters")
    if len(password) > 128:
        raise ValueError("Password must not exceed 128 characters")
    return True
```

**Prevention Tips:**

- Display constraint information in UI forms
- Implement client-side validation matching server rules
- Provide clear error messages indicating the constraints
- Use appropriate input types (e.g., password fields with length indicators)

---

### Problem 5: Enum Value Not in Allowed List

**Error Message:**

```json
{
  "type": "enum",
  "loc": ["body", "status"],
  "msg": "Input should be 'active', 'inactive' or 'pending'",
  "ctx": { "expected": "'active', 'inactive' or 'pending'" }
}
```

**Root Cause:**
The provided value doesn't match any of the allowed enum values defined in the schema.

**Solution:**

1. Review allowed enum values:

```yaml
# OpenAPI
status:
  type: string
  enum:
    - active
    - inactive
    - pending
```

2. Use type-safe enums in code:

```typescript
// TypeScript
enum UserStatus {
  Active = "active",
  Inactive = "inactive",
  Pending = "pending",
}

const request = {
  status: UserStatus.Active, // Type-safe
};
```

```python
# Python
from enum import Enum

class UserStatus(str, Enum):
    ACTIVE = "active"
    INACTIVE = "inactive"
    PENDING = "pending"

request = {"status": UserStatus.ACTIVE.value}
```

**Prevention Tips:**

- Generate client code from schemas to get type-safe enums
- Use autocomplete-enabled dropdowns in UI
- Document enum values in API documentation
- Consider using constants instead of magic strings

---

## Code Generation Failures

### Problem 6: TypeScript - Module Resolution Failure

**Error Message:**

```text
Error: Cannot find module './gen/models' or its corresponding type declarations.
```

**Root Cause:**
Generated TypeScript files aren't in the expected location or the module resolution configuration is incorrect.

**Solution:**

1. Verify code generation succeeded:

```bash
spikard generate openapi \
  ./api.yaml \
  --lang typescript \
  --out ./src/gen
```

2. Check `tsconfig.json` paths configuration:

```json
{
  "compilerOptions": {
    "baseUrl": ".",
    "paths": {
      "@gen/*": ["src/gen/*"]
    }
  }
}
```

3. Verify generated files exist:

```bash
ls -la src/gen/
# Should show models.ts, routes.ts and handlers.ts
```

**Prevention Tips:**

- Commit the generated directory: it also holds your handlers
- Use consistent output paths across the team
- Document code generation steps in README
- Run `spikard generate openapi ... --check` in CI

---

### Problem 7: Ruby - Syntax Error in Generated Code

**Error Message:**

```text
SyntaxError: unexpected token at 'def handle_request('
```

**Root Cause:**
The code generator produced invalid Ruby syntax, often due to schema edge cases or special characters in field names.

**Solution:**

1. Update the CLI. Current versions escape reserved words and special characters: a field named `class` becomes `class_` in the Ruby code and keeps its name on the wire.

2. Regenerate the code:

```bash
spikard generate openapi \
  ./api.yaml \
  --lang ruby \
  --out ./lib/gen
```

3. If the issue persists, report the schema pattern to the Spikard team.

**Prevention Tips:**

- Use `snake_case` for field names consistently
- Run syntax validation immediately after generation
- Enable strict validation mode during generation

---

### Problem 8: Python - Import Error for Generated Protobuf

**Error Message:**

```text
ImportError: cannot import name 'UserServiceStub' from 'gen.user_pb2_grpc'
```

**Root Cause:**
The generated Python code is missing or out of sync with the `.proto` files. `protoc` writes these modules for the
`grpcio` package, not for Spikard.

**Solution:**

1. Generate the Python code again:

```bash
python -m grpc_tools.protoc \
  --proto_path=. \
  --python_out=./gen \
  --grpc_python_out=./gen \
  user.proto
```

2. Verify both `*_pb2.py` and `*_pb2_grpc.py` files exist:

```bash
ls gen/
# Should show: user_pb2.py and user_pb2_grpc.py
```

3. Check import paths:

```python
# Use relative imports if in package
from .gen import user_pb2, user_pb2_grpc

# Or absolute imports
from gen import user_pb2, user_pb2_grpc
```

**Prevention Tips:**

- Add protobuf compilation to build scripts
- Use consistent proto file organization
- Version control `.proto` files, not generated code
- Document gRPC setup in project README

---

## Quality Validation Failures

### Problem 9: Python - pyrefly Type Error

**Error Message:**

```text
error: Incompatible return value type (got "dict[str, Any]", expected "UserResponse")
```

**Root Cause:**
The handler returns a plain dictionary instead of the typed response model, causing pyrefly strict mode to fail.

**Solution:**

Use proper type annotations and return types:

```python
# INCORRECT
def get_user(user_id: str):
    return {"id": user_id, "name": "John"}

# CORRECT
from msgspec import Struct

class UserResponse(Struct):
    id: str
    name: str

def get_user(user_id: str) -> UserResponse:
    return UserResponse(id=user_id, name="John")
```

**Prevention Tips:**

- Enable pyrefly in pre-commit hooks
- Use `preset = "strict"` in `[tool.pyrefly]` during development
- Generate type stubs from OpenAPI schemas
- Run type checking in CI/CD

---

### Problem 10: TypeScript - tsc Compilation Error

**Error Message:**

```text
error TS2322: Type 'string | undefined' is not assignable to type 'string'.
```

**Root Cause:**
Nullable fields in the schema aren't handled with proper type guards in TypeScript.

**Solution:**

Add proper null checks:

```typescript
// INCORRECT
function processUser(user: User) {
  const name: string = user.name; // user.name might be undefined
  console.log(name.toUpperCase());
}

// CORRECT
function processUser(user: User) {
  if (user.name) {
    const name: string = user.name;
    console.log(name.toUpperCase());
  } else {
    console.log("Name not provided");
  }
}

// OR use optional chaining
function processUser(user: User) {
  console.log(user.name?.toUpperCase() ?? "Name not provided");
}
```

**Prevention Tips:**

- Enable `strictNullChecks` in `tsconfig.json`
- Use non-nullable types in schemas where appropriate
- Apply consistent null-handling patterns
- Use TypeScript 4.4+ for improved type narrowing

---

### Problem 11: Ruby - Steep Type Mismatch

**Error Message:**

```text
Type mismatch: expected `String` but got `String | nil`
```

**Root Cause:**
Optional fields in the schema produce nullable types in Ruby, requiring explicit nil handling.

**Solution:**

Use proper type signatures and nil checks:

```ruby
# Add Steep type signature
# @type var user: User
# @type var name: String

user = get_user(id)

# INCORRECT
name = user.name
puts name.upcase

# CORRECT
if user.name
  name = user.name
  puts name.upcase
else
  puts "Name not available"
end
```

**Prevention Tips:**

- Use RBS type definitions
- Enable Steep in CI pipeline
- Use Sorbet for runtime type checking
- Mark required fields explicitly in schemas

---

### Problem 12: PHP - Mago Analysis Error

**Error Message:**

```text
Property App\Models\User::$email has no type specified.
```

**Root Cause:**
Generated PHP code lacks proper type hints, failing Mago's analysis.

**Solution:**

Ensure schema includes type information:

```yaml
# OpenAPI schema
User:
  type: object
  properties:
    id:
      type: string
      format: uuid
    email:
      type: string
      format: email
    age:
      type: integer
      minimum: 0
```

Generated code will include types:

```php
<?php

class User
{
    public function __construct(
        public string $id,
        public string $email,
        public int $age,
    ) {}
}
```

**Prevention Tips:**

- Use a PHP version that the [support matrix](reference/support-matrix.md) lists
- Specify formats in OpenAPI schema
- Run `mago analyze` locally, with `check-missing-type-hints = true` under `[analyzer]` in `mago.toml`
- Keep generated code in separate namespace

---

### Problem 13: Rust - Clippy Warnings as Errors

**Error Message:**

```text
error: this function has too many arguments (8/7)
  --> src/handlers.rs:42:1
```

**Root Cause:**
Generated Rust code violates Clippy's complexity limits, often due to handlers with many parameters.

**Solution:**

Refactor to use request objects:

```rust
// INSTEAD OF
fn handle_user(
    id: String,
    name: String,
    email: String,
    age: i32,
    // ... 8 parameters
) -> Result<Response> {
    // handler
}

// USE
#[derive(Deserialize)]
struct UserRequest {
    id: String,
    name: String,
    email: String,
    age: i32,
}

fn handle_user(req: UserRequest) -> Result<Response> {
    // handler
}
```

**Prevention Tips:**

- Group related parameters into structs
- Use the builder pattern for complex requests
- Run `cargo clippy` before committing
- Configure Clippy to allow specific warnings if needed

---

## Integration Issues

### Problem 14: CORS Preflight Request Failing

**Error Message (Browser Console):**

```text
Access to fetch at 'https://api.example.com/users' from origin 'http://localhost:3000'
has been blocked by CORS policy: Response to preflight request doesn't pass access
control check: No 'Access-Control-Allow-Origin' header is present.
```

**Root Cause:**
The server doesn't respond to OPTIONS requests or doesn't include required CORS headers.

**Solution:**

Configure CORS middleware:

```python
# Python
from spikard import App, CorsConfig

app = App()

cors = CorsConfig(
    allowed_origins=["http://localhost:3000"],
    allowed_methods=["GET", "POST"],
    allowed_headers=["content-type", "authorization"],
)


@app.get("/users", middleware={"cors": cors})
async def list_users() -> dict:
    return {"users": []}
```

```ruby
# Ruby
require "spikard"

app = Spikard::App.new

cors = Spikard::CorsConfig.new(
  allowed_origins: ["http://localhost:3000"],
  allowed_methods: ["GET", "POST"],
  allowed_headers: ["content-type", "authorization"]
)

app.get("/users", middleware: { cors: cors }) do
  { users: [] }
end
```

**Prevention Tips:**

- Enable CORS in development mode
- Use environment-specific CORS configurations
- Test with actual frontend URLs, not just curl
- Log CORS headers in development

---

### Problem 15: Authentication Token Validation Failure

**Error Message:**

```json
{
  "type": "https://goldziher.github.io/spikard/errors/unauthorized",
  "title": "Unauthorized",
  "status": 401,
  "detail": "The credentials are missing or invalid",
  "code": "unauthorized"
}
```

**Root Cause:**
The request has no bearer token, or the token is expired, malformed, signed with another key, or issued for another audience or by another issuer. The response is the same in every case. The server logs the reason at `info` level, in the `reason` field of the event `JWT authentication failed`.

**Solution:**

1. Verify token structure and expiration:

```python
# Python
import jwt
from datetime import datetime

def verify_token(token: str) -> dict:
    try:
        payload = jwt.decode(
            token,
            key="your-secret-key",
            algorithms=["HS256"]
        )

        # Check expiration
        if payload.get('exp', 0) < datetime.now().timestamp():
            raise ValueError("Token expired")

        return payload
    except jwt.InvalidTokenError as e:
        raise ValueError(f"Invalid token: {e}")
```

2. Include valid token in requests:

```typescript
// TypeScript
const response = await fetch("/api/users", {
  headers: {
    Authorization: `Bearer ${validToken}`,
  },
});
```

**Prevention Tips:**

- Use standard JWT libraries (don't roll your own)
- Set reasonable token expiration times
- Implement token refresh mechanisms
- Log authentication failures for debugging
- Use environment variables for secrets

---

### Problem 16: Request Body Too Large

**Error Message:**

```json
{
  "type": "https://goldziher.github.io/spikard/errors/payload-too-large",
  "title": "Payload Too Large",
  "status": 413,
  "detail": "The request body exceeds the limit of 1048576 bytes",
  "code": "payload_too_large"
}
```

**Root Cause:**
The request payload exceeds the body limit of the route.

**Solution:**

Raise the limit on the route that needs it:

```python
# Python
from spikard import App, Body

app = App()


@app.post("/imports", middleware={"body_limit": 20 * 1024 * 1024})  # 20 MB
async def import_data(rows: Body[list]) -> dict:
    return {"rows": len(rows)}
```

**Prevention Tips:**

- Set appropriate limits for your use case
- Use streaming for large file uploads
- Implement chunked uploads for very large files
- Document size limits in API documentation

---

## Runtime Errors

### Problem 17: Handler Timeout

**Error Message:**

```json
{
  "type": "https://goldziher.github.io/spikard/errors/request-timeout",
  "title": "Request Timeout",
  "status": 408,
  "detail": "The request did not complete within the time limit",
  "code": "request_timeout"
}
```

**Root Cause:**
The handler takes longer than the configured timeout to execute, usually due to slow database queries or external API calls.

**Solution:**

1. Optimize slow operations:

```python
# SLOW - sequential database calls
async def get_user_data(user_id: str):
    user = await db.get_user(user_id)
    posts = await db.get_posts(user_id)
    comments = await db.get_comments(user_id)
    return {"user": user, "posts": posts, "comments": comments}

# FAST - parallel database calls
import asyncio

async def get_user_data(user_id: str):
    user, posts, comments = await asyncio.gather(
        db.get_user(user_id),
        db.get_posts(user_id),
        db.get_comments(user_id)
    )
    return {"user": user, "posts": posts, "comments": comments}
```

2. Or increase timeout for specific endpoints:

```python
from spikard import App

app = App()


@app.get("/reports", middleware={"request_timeout": 60})  # 60 seconds
async def reports() -> dict:
    return {"status": "ok"}
```

3. Move long work to an external task queue, such as one on Redis or RabbitMQ, and answer the request at once.

**Prevention Tips:**

- Profile handler performance
- Add database query indexes
- Use caching for frequently accessed data
- Implement request queuing for expensive operations
- Set realistic timeout values

---

### Problem 18: Dependency Injection Failure

**Error Message:**

```json
{
  "type": "https://goldziher.github.io/spikard/errors/dependency-error",
  "title": "Dependency Resolution Failed",
  "status": 500,
  "detail": "A dependency of the route could not be resolved",
  "code": "dependency_error"
}
```

**Root Cause:**
A Rust route names a dependency that the server configuration does not provide, or its factory failed. The log of the
server names the dependency.

**Solution:**

Register the key with `provide_value` or `provide_factory`, and name the same key in `handler_dependencies`. See
[Dependency Injection](guides/dependency-injection.md). Python has `app.provide`. The other bindings have no dependency
injection API: create shared objects at module level there.

**Prevention Tips:**

- Register every dependency before the application starts

---

### Problem 19: Server-Sent Events Stop or Are Missing

**Symptom:**

The stream ends, or the client does not get some of the events.

**Root Cause:**
The stream ends when `next_event` of the producer returns `None`, or after 60 seconds without an event. An event that does
not match the schemas of the `SseRoute` is not sent, and the server logs its failure.

**Solution:**

Return `None` only when the stream is over, and make each event match the schema. If the events are further apart than 60
seconds, raise `stream_idle_timeout_ms` in `ServerConfig`. Rust, Python, TypeScript and Ruby register Server-Sent Events; see [Streaming](concepts/streaming.md).

**Prevention Tips:**

- The server sends a keep-alive comment every 15 seconds for proxies. It does not count for the idle timeout
- Set the read timeout of a proxy above 15 seconds
- Read `SseContext::last_event_id` in the factory, so that a client that connects again gets the events it missed

---

### Problem 20: Memory Grows with Open WebSocket Connections

**Symptom:**

The memory of the process grows with the number of clients and does not go down.

**Root Cause:**
Clients that lose their network do not close the connection. The server closes a connection without a message for 60
seconds, unless `stream_idle_timeout_ms` is `0`; pings do not count. It accepts 10,000 open connections on each route by
default, and answers `503` above that.

**Solution:**

- Lower `max_connections` in `WebSocketConfig`, or `stream_idle_timeout_ms` in `ServerConfig`
- Let a client that stays connected send a message at an interval shorter than that timeout
- Keep the state of a client in its handler, which is dropped with the connection, and stop your own tasks with
  `WebSocketContext::cancellation`

WebSocket routes are available in Rust, Python, TypeScript and Ruby; see [Streaming](concepts/streaming.md).

**Prevention Tips:**

- Monitor the number of open connections and the memory of the process

---

## gRPC-Specific Issues

These apply to gRPC clients and servers built with other libraries. Spikard serves gRPC methods in the Rust crates only:
see [Getting Started with gRPC](guides/grpc-getting-started.md).

### Problem 21: Protobuf Serialization Error

**Error Message:**

```text
grpc._channel._InactiveRpcError: <_InactiveRpcError of RPC that terminated with:
    status = StatusCode.INVALID_ARGUMENT
    details = "Failed to parse request proto: invalid wire type"
```

**Root Cause:**
The client is sending a protobuf message that doesn't match the expected schema, often due to version mismatch between client and server.

**Solution:**

1. Ensure client and server use same `.proto` files:

```bash
# Regenerate both client and server code
protoc --python_out=. --grpc_python_out=. user.proto
```

2. Verify message creation:

```python
# Python
import user_pb2

# INCORRECT - missing required fields
request = user_pb2.GetUserRequest()

# CORRECT
request = user_pb2.GetUserRequest(id="user_123")

# Or use dict syntax
request = user_pb2.GetUserRequest(**{"id": "user_123"})
```

3. Check for breaking changes in `.proto`:

```protobuf
// OLD
message UserRequest {
  string id = 1;
}

// NEW - breaking change (field number changed)
message UserRequest {
  string user_id = 1;  // Changed field name AND number
}

// CORRECT - non-breaking change (field renamed but number kept)
message UserRequest {
  string user_id = 1;  // Renamed but kept field number
}
```

**Prevention Tips:**

- Version your `.proto` files
- Never change field numbers
- Use reserved fields for deleted fields
- Test serialization round-trips
- Keep `.proto` files in a shared repository

---

### Problem 22: gRPC Status Code UNAVAILABLE

**Error Message:**

```text
grpc._channel._InactiveRpcError: <_InactiveRpcError of RPC that terminated with:
    status = StatusCode.UNAVAILABLE
    details = "failed to connect to all addresses"
```

**Root Cause:**
The gRPC server is not running, the address is incorrect, or there's a network connectivity issue.

**Solution:**

1. Verify server is running:

```bash
# Check if server is listening
lsof -i :50051

# Or use netstat
netstat -an | grep 50051
```

2. Check connection configuration:

```python
# Python
import grpc
from user_pb2_grpc import UserServiceStub

# INCORRECT - wrong port
channel = grpc.insecure_channel('localhost:50050')

# CORRECT
channel = grpc.insecure_channel('localhost:50051')
stub = UserServiceStub(channel)
```

3. Add retry logic:

```python
# Python
import grpc
from grpc import StatusCode

def call_with_retry(stub, request, max_retries=3):
    for attempt in range(max_retries):
        try:
            return stub.GetUser(request)
        except grpc.RpcError as e:
            if e.code() == StatusCode.UNAVAILABLE:
                if attempt < max_retries - 1:
                    time.sleep(2 ** attempt)  # Exponential backoff
                    continue
            raise
```

**Prevention Tips:**

- Use health check endpoints
- Implement connection pooling
- Add circuit breakers for resilience
- Monitor gRPC server metrics
- Use service discovery in production

---

### Problem 23: gRPC Metadata Not Propagated

**Error Message:**

```text
NoMethodError: undefined method 'get' for nil:NilClass
  # When trying to access metadata
```

**Root Cause:**
gRPC metadata (headers) aren't being properly set or accessed on the client or server side.

**Solution:**

1. Set metadata on client:

```python
# Python
import grpc

channel = grpc.insecure_channel('localhost:50051')
stub = UserServiceStub(channel)

# Add metadata
metadata = [
    ('authorization', 'Bearer token123'),
    ('x-request-id', 'req_456')
]

response = stub.GetUser(request, metadata=metadata)
```

2. Access metadata on server:

```python
# Python
class UserService:
    def GetUser(self, request, context):
        # Access metadata
        metadata = dict(context.invocation_metadata())
        auth_token = metadata.get('authorization')

        if not auth_token:
            context.abort(grpc.StatusCode.UNAUTHENTICATED,
                         'Missing authorization header')

        return user_pb2.User(id=request.id, name="John")
```

**Prevention Tips:**

- Document required metadata fields
- Validate metadata early in handlers
- Use interceptors for common metadata handling
- Log metadata for debugging

---

### Problem 24: gRPC Streaming Deadlock

**Error Message:**

```text
Deadlock detected: client waiting for server response while server waiting for client message
```

**Root Cause:**
Bidirectional streaming has improper flow control, causing both sides to wait for each other.

**Solution:**

Implement proper streaming patterns:

```python
# Python - INCORRECT (deadlock)
def bidi_stream(request_iterator):
    responses = []
    # Trying to read all requests before sending responses
    for request in request_iterator:
        responses.append(process(request))

    # Never reaches here because client is waiting for response
    for response in responses:
        yield response

# CORRECT - interleaved reading and writing
def bidi_stream(request_iterator):
    for request in request_iterator:
        response = process(request)
        yield response  # Send immediately
```

```typescript
// TypeScript - bidirectional streaming
async function* bidiStream(requests: AsyncIterable<Request>): AsyncIterable<Response> {
  for await (const request of requests) {
    const response = await processRequest(request);
    yield response; // Stream responses as they're ready
  }
}
```

**Prevention Tips:**

- Use unary or server/client streaming when possible
- Implement timeouts for streaming calls
- Test streaming with various message patterns
- Document expected message flow

---

### Problem 25: gRPC Large Message Error

**Error Message:**

```text
grpc._channel._InactiveRpcError: <_InactiveRpcError of RPC that terminated with:
    status = StatusCode.RESOURCE_EXHAUSTED
    details = "Received message larger than max (4194304 vs. 4194304)"
```

**Root Cause:**
The gRPC message exceeds the default 4MB size limit.

**Solution:**

1. Increase message size limits:

```python
# Python - Server
server = grpc.server(
    futures.ThreadPoolExecutor(max_workers=10),
    options=[
        ('grpc.max_receive_message_length', 50 * 1024 * 1024),  # 50MB
        ('grpc.max_send_message_length', 50 * 1024 * 1024),
    ]
)
```

```python
# Python - Client
channel = grpc.insecure_channel(
    'localhost:50051',
    options=[
        ('grpc.max_receive_message_length', 50 * 1024 * 1024),
        ('grpc.max_send_message_length', 50 * 1024 * 1024),
    ]
)
```

2. Or use streaming for large data:

```protobuf
// Instead of single large message
service FileService {
  rpc Upload(FileUploadRequest) returns (FileUploadResponse);
}

// Use streaming
service FileService {
  rpc Upload(stream FileChunk) returns (FileUploadResponse);
}

message FileChunk {
  bytes content = 1;
  int64 offset = 2;
}
```

**Prevention Tips:**

- Use streaming for large payloads
- Implement chunking for file transfers
- Set appropriate size limits
- Monitor message sizes in production
- Consider alternative protocols for very large data

---

## General Debugging Tips

### Enable Debug Logging

In Rust, install a `tracing` subscriber that reads `RUST_LOG`, and set `RUST_LOG=debug`. The server opens the span
`http.server.request` for every request; the log lines of a request are inside it, with the ID of the request in the
field `http.request.id`.

### Validate Schemas

```bash
spikard validate openapi openapi.yaml
spikard validate asyncapi asyncapi.yaml
spikard validate protobuf user.proto
```

### Test Generated Code

```bash
# Python
pyrefly check gen/

# TypeScript
tsc --noEmit

# Ruby
steep check

# PHP
mago analyze

# Rust
cargo clippy -- -D warnings
```

### Check Version Compatibility

```bash
# Verify Spikard version
spikard --version
```

---

## Getting Help

If you encounter an issue not covered in this guide:

1. Check the [Spikard documentation](https://goldziher.github.io/spikard)
2. Search [GitHub issues](https://github.com/Goldziher/spikard/issues)
3. Review the [examples](guides/examples.md)
4. Ask in the [community Discord](https://discord.gg/pXxagNK2zN)
5. Report bugs with minimal reproduction case

When reporting issues, include:

- Spikard version (`spikard --version`)
- Language and runtime version
- Complete error message
- Minimal schema that reproduces the issue
- Steps to reproduce
