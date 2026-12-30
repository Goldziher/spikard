# spikard-cli

Command-line interface for building and validating Spikard applications: project scaffolding, code generation, schema validation, and an MCP server for coding agents.

## Install

```sh
npm install -g @spikard/cli                    # needs Node.js, no Rust
brew install goldziher/tap/spikard             # needs Homebrew, no Rust
cargo binstall spikard-cli                     # prebuilt binary
cargo install spikard-cli                      # compiles from source
```

Archives with the binary for Linux (glibc 2.28 or later), macOS on Apple silicon and Windows on x86-64 are on the [releases page](https://github.com/Goldziher/spikard/releases).

For usage and documentation, see the [Spikard documentation](https://goldziher.github.io/spikard/cli/usage/).

## Generators of this repository

The generators for AsyncAPI fixtures, AsyncAPI test applications and the PHP DTO classes are not commands of `spikard`. In a checkout, run `cargo run -p spikard-cli --example repository-tools -- --help`.

## License

MIT — see [LICENSE](https://github.com/Goldziher/spikard/blob/main/LICENSE).
