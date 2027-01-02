# Examples

Each program on this page is a file in [`examples/`](https://github.com/Goldziher/spikard/tree/main/examples) and has a
test there. The programs in the list below do not work with the published packages. A binding without a tab has no example
for the topic yet; the README of its language in that directory gives the reason.

!!! warning "Some programs do not work with the published packages"
    Up to and including 0.18, the packages lack a part of the API that these programs use:

    - Go and C#: every program. They use handler types, such as `Request`. The server part of the Go package also needs
      handler functions that the C ABI does not have yet ([#253](https://github.com/Goldziher/spikard/issues/253)).
    - Java: the test on this page. It needs `Server`, `App.config` and `App.start`.
    - Elixir: the error-handling program, and the handler test. `Spikard.Request` was named `Spikard.Conn`.
    - TypeScript: the authentication program. The `App` of 0.18 ignores the authentication options, so do not use this
      program with it.

## Validate a request body

Each route declares what it accepts. A body that does not match gets a `422` response with problem details, and the
handler does not run.

=== "Python"

    --8<-- "snippets/python/validation/app.md"

=== "TypeScript"

    --8<-- "snippets/typescript/validation/app.md"

=== "Ruby"

    --8<-- "snippets/ruby/validation/app.md"

=== "PHP"

    --8<-- "snippets/php/validation/app.md"

=== "Elixir"

    --8<-- "snippets/elixir/validation/app.md"

=== "Go"

    --8<-- "snippets/go/validation/app.md"

=== "Java"

    --8<-- "snippets/java/validation/app.md"

=== "C#"

    --8<-- "snippets/csharp/validation/app.md"

=== "Rust"

    `request_body`, `response_body` and `params` take a type that implements `spikard::Schema`. `spikard::impl_schema!`
    implements it for a type that derives `schemars::JsonSchema`.

    --8<-- "snippets/rust/validation/app.md"

## Authenticate a request

One route needs a JWT, one a JWT with a role, and one an API key. The programs read their secrets from the environment.

=== "Python"

    --8<-- "snippets/python/auth/app.md"

=== "TypeScript"

    --8<-- "snippets/typescript/auth/app.md"

=== "Ruby"

    --8<-- "snippets/ruby/auth/app.md"

=== "PHP"

    --8<-- "snippets/php/auth/app.md"

=== "Elixir"

    --8<-- "snippets/elixir/auth/app.md"

=== "Rust"

    --8<-- "snippets/rust/auth/app.md"

## Return an error

The programs answer with RFC 9457 problem details for an error that the handler expects.

=== "Python"

    --8<-- "snippets/python/error-handling/app.md"

=== "TypeScript"

    --8<-- "snippets/typescript/error-handling/app.md"

=== "Ruby"

    --8<-- "snippets/ruby/error-handling/app.md"

=== "PHP"

    --8<-- "snippets/php/error-handling/app.md"

=== "Elixir"

    --8<-- "snippets/elixir/error-handling/app.md"

=== "Go"

    --8<-- "snippets/go/error-handling/app.md"

=== "Java"

    --8<-- "snippets/java/error-handling/app.md"

=== "C#"

    --8<-- "snippets/csharp/error-handling/app.md"

=== "Rust"

    --8<-- "snippets/rust/error-handling/app.md"

## Test an application

The program under test:

=== "Python"

    --8<-- "snippets/python/testing/app.md"

=== "TypeScript"

    --8<-- "snippets/typescript/testing/handlers.md"

    --8<-- "snippets/typescript/testing/app.md"

=== "Ruby"

    --8<-- "snippets/ruby/testing/app.md"

=== "PHP"

    --8<-- "snippets/php/testing/handler.md"

    --8<-- "snippets/php/testing/app.md"

=== "Elixir"

    --8<-- "snippets/elixir/testing/handler.md"

    --8<-- "snippets/elixir/testing/app.md"

=== "Go"

    --8<-- "snippets/go/testing/app.md"

=== "Java"

    --8<-- "snippets/java/testing/app.md"

=== "C#"

    --8<-- "snippets/csharp/testing/app.md"

=== "Rust"

    --8<-- "snippets/rust/testing/app.md"

Its tests call a handler directly, or send requests to the running application:

=== "Python"

    --8<-- "snippets/python/testing/test.md"

=== "TypeScript"

    --8<-- "snippets/typescript/testing/test.md"

=== "Ruby"

    --8<-- "snippets/ruby/testing/test.md"

=== "PHP"

    --8<-- "snippets/php/testing/test.md"

=== "Elixir"

    --8<-- "snippets/elixir/test/test.md"

=== "Go"

    --8<-- "snippets/go/testing/test.md"

=== "Java"

    --8<-- "snippets/java/testing/test.md"

=== "C#"

    --8<-- "snippets/csharp/tests/test.md"

=== "Rust"

    --8<-- "snippets/rust/testing/in-process.md"

## Rust only

No binding exposes these features today.

### Lifecycle hooks

--8<-- "snippets/rust/lifecycle-hooks/app.md"

### Dependency injection

--8<-- "snippets/rust/dependency-injection/app.md"

### Server-Sent Events

--8<-- "snippets/rust/sse/app.md"

### WebSocket

--8<-- "snippets/rust/websocket/app.md"
