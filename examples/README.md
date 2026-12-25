# Examples

Applications, one directory per language and topic, each with tests. The SQL example has no server. Some examples
[do not work yet](#examples-that-do-not-work-yet).

- [Rust](rust/README.md)
- [Python](python/README.md)
- [TypeScript](typescript/README.md)
- [Ruby](ruby/README.md)
- [PHP](php/README.md)
- [Elixir](elixir/README.md)
- [Go](go/README.md)
- [Java](java/README.md)
- [C#](csharp/README.md)
- [SQL](sql/get-user/README.md)

Spikard is experimental and pre-1.0: the examples follow the current source, not the latest release.

## Examples that do not work yet

These examples do not work with the current source. They wait for changes to the packages:

- `go/` and `csharp/`: all. They use handler types, such as `Request`, that the packages do not have.
- `java/`: the tests. The programs use the existing API, but the tests need `Server`, `App.config` and `App.start`, which
  the package does not have. The tests do not compile, so no Java program is tested.
- `elixir/hello-world`, `elixir/error-handling` and the handler test of `elixir/testing`. `Spikard.Request` is named
  `Spikard.Conn`. The handler test does not compile, so `mise run examples:elixir` fails for all Elixir examples. The
  programs in `elixir/validation`, `elixir/auth` and `elixir/testing` use only the existing API.
- `typescript/auth`. The `App` of the package has no authentication options yet, so do not use this program. The types of
  the package also reject `app.get(path, handler)`, so the type check, and with it `mise run examples:typescript`, fails.
- `typescript/openapi`: the type check. The program works, but the package does not export the types `TypedRequest` and
  `TypedResponse` that the generated `api/routes.ts` imports.

## Test the examples

```bash
mise run examples:rust
mise run examples:python
mise run examples:typescript
mise run examples:ruby
mise run examples:php
mise run examples:elixir
mise run examples:go
mise run examples:java
mise run examples:csharp
```

Each task runs `run_tests.py`, which prints the number of tests that passed and compares the number of each example with
`test-counts.toml`. It fails on a difference, so an example that no test covers, or a run that collects nothing, is not
reported as a pass. `mise run examples:check` tests the script itself.

## Add an example

1. Create `<language>/<topic>/` with the program, its tests and a `README.md` that has the run command and the expected
   output. Use only the public API of the package. For Rust, also add a `[[bin]]` to `rust/Cargo.toml` and the test module
   to `rust/tests/examples.rs`.
2. Let the program read its port from the environment variable `PORT`, with 8000 as the default, and let the test start it
   on a free port. If the package has a `start` function, start the app on port 0 instead. Send a request, and check the
   status and the body. For PHP, Elixir, Java and C#, name the test class or file
   after the topic, because `run_tests.py` counts by that name.
3. Add the topic and its number of tests to `test-counts.toml`, and to the table in the README of the language.
4. If a binding does not support a topic, list it in the README of the language with its tracking issue. Do not write code
   against a planned API.

## Regions

The documentation takes its code blocks from marked regions of these files. A region starts with a comment
`region: <name>` and ends with a comment `endregion`:

```python
# region: app
app = App()
# endregion
```

Use the comment syntax of the file: `#`, `//` or `--`. A name has lower-case letters, digits, `-` and `_`, and is unique
within `<language>/<topic>/`. The region `app` of `python/hello-world/` becomes
`docs/snippets/python/hello-world/app.md`: run `mise run docs:render` after you change a region, and include the file in a
page. The docs build fails on a region that no page includes.
