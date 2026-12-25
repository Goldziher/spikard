# Examples

Runnable applications, one directory per language and topic. CI starts every example and checks its responses.

- [Rust](rust/README.md)
- [Python](python/README.md)
- [TypeScript](typescript/README.md)
- [Ruby](ruby/README.md)

Spikard is experimental and pre-1.0: the examples follow the current source, not the latest release.

## Test the examples

```bash
mise run examples:rust
mise run examples:python
mise run examples:typescript
mise run examples:ruby
```

Each task runs `run_tests.py`, which prints the number of tests that passed and compares the number of each example with
`test-counts.toml`. It fails on a difference, so an example that no test covers, or a run that collects nothing, is not
reported as a pass. `mise run examples:check` tests the script itself.

## Add an example

1. Create `<language>/<topic>/` with the program, its tests and a `README.md` that has the run command and the expected
   output. Use only the public API of the package. For Rust, also add a `[[bin]]` to `rust/Cargo.toml` and the test module
   to `rust/tests/examples.rs`.
2. Let the test start the program on the port in `SPIKARD_SERVER_PORT`, send a request, and check the status and the body.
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

Rust and TypeScript use `//` instead of `#`. A name is unique within its file, and regions do not nest.
