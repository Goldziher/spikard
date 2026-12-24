# Contributing to Spikard

Thanks for your interest in contributing to Spikard! This guide covers how to set up your environment, run tests, and submit changes.

For full documentation, visit [the documentation site](https://goldziher.github.io/spikard).

## Where to start

Spikard is experimental and pre-1.0, which means contributions land quickly and genuinely shape the design.

- **[Good first issues](https://github.com/Goldziher/spikard/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22)** — scoped to be finishable in an evening. Most are self-contained documentation snippets for a single binding: no architecture knowledge needed, and a good way to learn one binding's surface.
- **[Help wanted](https://github.com/Goldziher/spikard/issues?q=is%3Aissue+is%3Aopen+label%3A%22help+wanted%22)** — larger subsystems from the [roadmap](https://goldziher.github.io/spikard/roadmap/), each backed by an ADR describing the intended design. Worth commenting on the issue before starting so effort is not duplicated.
- **Found something wrong?** Opening an issue is a contribution. Rough edges in the API, confusing errors, and docs that do not match reality are all worth reporting.

Before opening a PR, run `mise run check` (formatting, linting, and docs consistency).

## Prerequisites

- Rust 1.99+ (edition 2024)
- Node.js 22+ and pnpm 12.11.2
- Python 3.11+
- Ruby 3.3+
- PHP 8.3+ (optional)
- Elixir 1.18+ with OTP 27+ (optional)
- [mise](https://mise.jdx.dev/) (toolchain and task runner)

## Setup

```bash
git clone https://github.com/goldziher/spikard.git
cd spikard
mise run setup
```

This installs all language dependencies and pre-commit hooks.

## Development Workflow

### Building

```bash
mise run build              # Build everything
mise run build:rust         # Rust core only
mise run build:python       # Python bindings
mise run build:node         # Node.js bindings
mise run build:ruby         # Ruby bindings
mise run build:php          # PHP bindings
mise run build:elixir       # Elixir bindings
```

### Testing

```bash
mise run test               # Run all test suites
mise run test:rust          # Rust tests
mise run test:python        # Python tests
mise run test:js            # TypeScript tests
mise run test:elixir        # Elixir tests
```

### Linting & Formatting

```bash
mise run lint               # Check all code quality
mise run format             # Apply formatting
```

Run these before opening a PR. The CI pipeline enforces them.

## Code Quality Standards

| Language   | Linter / Type Checker        | Coverage Threshold |
| ---------- | ---------------------------- | ------------------ |
| Rust       | `clippy -D warnings`         | 95%+               |
| Python     | `pyrefly check`, `ruff`      | 80%+               |
| TypeScript | Strict mode, `biome`         | 80%+               |
| Ruby       | `rubocop`, `steep`           | 80%+               |
| PHP        | `phpstan` level max          | 80%+               |
| Elixir     | `credo --strict`, `dialyzer` | 80%+               |

## Architecture

Spikard follows a **thin binding pattern**: all business logic lives in the Rust core (`crates/spikard` and `crates/spikard-http`). Language bindings are thin wrappers that handle type conversion and expose idiomatic APIs. Never duplicate logic across bindings.

Spikard supports code generation from OpenAPI, GraphQL, gRPC/Protobuf, AsyncAPI, and JSON-RPC specifications.

See [Architecture Decision Records](docs/adr/) for design rationale.

## Adding Features

1. Implement the feature in the Rust core first
2. Expose it through the binding crates (spikard-py, spikard-node, spikard-rb, spikard-php, spikard-elixir)
3. Add fixture-driven tests under `testing_data/` and corresponding test cases
4. Update examples if applicable

## Submitting a Pull Request

1. Fork the repo and create a feature branch from `main`
2. Make your changes
3. Run `mise run lint` and `mise run test` — both must pass
4. Update `CHANGELOG.md` if applicable
5. Submit a PR with a clear description of the change

## Reporting Issues

Open an issue at [github.com/goldziher/spikard/issues](https://github.com/goldziher/spikard/issues).

## License

By contributing, you agree that your contributions will be licensed under the MIT License.
