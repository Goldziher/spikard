# Validation Flows

Validation keeps handlers simple by enforcing contracts at the edge.

## Basic validation

Define schemas to validate incoming data with strongly-typed structures. Let the framework validate before your handler runs.

=== "Python"

    --8<-- "snippets/python/validation/app.md"

=== "TypeScript"

    --8<-- "snippets/typescript/validation/app.md"

=== "Ruby"

    --8<-- "snippets/ruby/validation/app.md"

=== "PHP"

    --8<-- "snippets/php/validation/app.md"

=== "Rust"

    `request_body`, `response_body` and `params` take a type that implements `spikard::Schema`. `spikard::impl_schema!`
    implements it for a type that derives `schemars::JsonSchema`.

    --8<-- "snippets/rust/validation_basic.md"

## Request body validation

Define schemas to automatically validate incoming JSON payloads. Invalid requests are rejected before reaching your handler.

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Query parameter validation

Validate URL query strings with type constraints and custom rules.

In Python, put a constraint in `Annotated`, from `annotated_types` or `msgspec.Meta`, or pass a JSON Schema as the
`schema` of `Query`. `Path`, `Header` and `Cookie` take the same argument. Registering the route raises `ValueError` for
a constraint that JSON Schema cannot express.

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Path parameter validation

Validate URL path segments with type checking and format constraints.

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Response schemas

Set `response_validation` in `ServerConfig` to check JSON responses against the response schema of their route. It is off by default. [Response validation](../concepts/validation.md#response-validation) describes the modes.

## Error format

A request that fails validation gets a `422` response with an RFC 9457 problem document.

## Testing validation

Verify that schemas correctly validate inputs and reject invalid data.

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Best practices

- **Keep schemas in version control** - Track schema changes alongside code changes to maintain API contract history
- **Generate OpenAPI/AsyncAPI specs** - Use CLI generators to create fixtures and tests from schemas
- **Test validation thoroughly** - Add tests for both valid inputs and all rejection cases
- **Document validation rules** - Add comments or descriptions to schema fields explaining constraints
- **Use semantic error codes** - Return structured error responses that clients can handle programmatically
