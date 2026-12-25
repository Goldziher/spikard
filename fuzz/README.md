# Fuzz targets

[cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) targets for the code that reads untrusted input. This package is its own workspace, so normal builds do not compile it.

| Target | Input reaches |
| --- | --- |
| `query` | The query string parser and parameter coercion |
| `urlencoded` | Both form body parsers: the body middleware and the validating handler |
| `multipart` | Both multipart parsers, with the boundary from the header and from the body |
| `cookie` | The `Cookie` header parser |
| `content_type` | `Content-Type` validation and the choice of body parser |
| `jsonrpc` | JSON-RPC envelopes |
| `openapi` | The OpenAPI loader of the CLI |
| `asyncapi` | The AsyncAPI loader of the CLI, and the server's parser and message validation |
| `ffi_strings` | Every C ABI entry point that takes a string |

The HTTP targets send requests through a router built by `Server::with_handlers`, because the parsers are private to `spikard-http`.

## Run

Install the tools once:

```sh
rustup toolchain install nightly
cargo install cargo-fuzz --version 0.13.2 --locked
```

Run every target for a minute each, or one for longer:

```sh
python3 fuzz/run.py
python3 fuzz/run.py --seconds 600 query
```

A crashing input is written to `fuzz/artifacts/<target>/`. Reproduce it from the repository root:

```sh
cargo +nightly fuzz run <target> fuzz/artifacts/<target>/<file>
```

Fix the bug in the same pull request with a regression test, or file an issue.

## Check the targets

`python3 fuzz/run.py --planted-bug` builds each target with a deliberate panic behind its parser and fails unless every target finds it. Run it after changing a target.

`python3 fuzz/run.py --check` builds nothing. It fails when a target has no seeds or when `ffi_strings` misses an entry point, for example after the C ABI is regenerated.

## Seeds

`seeds/<target>/` holds the committed starting inputs. The first lines of each target's source describe its input format. Inputs that the fuzzer discovers go to `corpus/`, which is not committed. No seed may contain `~`, the byte that triggers the planted bug.
