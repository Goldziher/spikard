# Spikard Init Command

`spikard init` creates a starter project for a supported binding, with package
metadata, an entrypoint and starter tests.

Each starter serves `/health` from the `App` of its package, except the Rust one, which serves the same answer at `/`.
The server listens on `127.0.0.1` unless `HOST` names another address.

!!! note "PHP needs two more steps"
    Packagist serves only the PHP extension, so `composer install` alone does not work in the PHP starter. First install
    the extension and add the library with the class `Spikard\App`, as [Installation](installation.md) shows.

## Quick Start

```bash
spikard init my_api --lang python --dir .
cd my_api
uv sync
uv run python -m my_api.app
```

## Command Shape

```bash
spikard init <project-name> [--lang <language>] [--dir <parent-directory>] [--here] [--from <spec>] [--dry-run] [--force]
```

### Options

- `project-name` - required positional project name
- `--lang` / `-l` - one of `python`, `typescript`, `rust`, `ruby`, `php`, `elixir`, default `python`
- `--dir` / `-d` - parent directory to create the project inside, default `.`
- `--here` - create the project in `--dir` itself, not in a new directory below it. Without `--dir` and `--root`, that is
  the working directory, also inside another Spikard project
- `--from` - OpenAPI, AsyncAPI, OpenRPC, GraphQL or Protobuf schema to start from. It is copied to `api/` unless it is in
  the project already, and its code is generated in the same run
- `--dry-run` - print the files and write nothing
- `--force` - replace existing files

### Existing directories

`init` works in an empty directory and in a repository that holds other files:

```bash
git clone <your-repository> my_api
cd my_api
spikard init my_api --lang python --here
```

It writes all files or none. If files are in its way, it lists every one, exits with code 5 and writes nothing. An
existing `README.md` or `.gitignore` stays as it is.

## Supported Bindings

| Language   | Tooling                          | Starter entrypoint     |
| ---------- | -------------------------------- | ---------------------- |
| Python     | `uv`, `pytest`, `ruff`           | `src/<package>/app.py` |
| TypeScript | `pnpm`, `tsc`, `vitest`          | `src/server.ts`        |
| Rust       | `cargo`                          | `src/main.rs`          |
| Ruby       | `bundler`, `rspec`, `rbs`        | `bin/server`           |
| PHP        | `composer`, `phpunit`, `phpstan` | `bin/server.php`       |
| Elixir     | `mix`, `ExUnit`                  | `run.exs`              |

Every project also gets:

- `spikard.toml` and the example schema `api/openapi.yaml`. Run `spikard generate` in the project to generate handlers
  from the schema. See [the project file](../cli/usage.md#project-file).
- `AGENTS.md`, with the commands of the project for coding agents.
- `.mcp.json`, which starts the [MCP server](../mcp.md) of Spikard.

## Example Output

### Python

```bash
spikard init user_service --lang python --dir .
```

Creates:

```text
user_service/
├── pyproject.toml
├── README.md
├── src/user_service/
│   ├── __init__.py
│   └── app.py
└── tests/
    └── test_app.py
```

### TypeScript

```bash
spikard init user-service --lang typescript --dir .
```

Creates:

```text
user-service/
├── package.json
├── pnpm-workspace.yaml
├── tsconfig.json
├── vitest.config.ts
├── src/
│   ├── app.ts
│   └── server.ts
└── tests/
    └── app.spec.ts
```

### Rust

```bash
spikard init user_service --lang rust --dir .
```

Creates:

```text
user_service/
├── Cargo.toml
├── src/
│   ├── lib.rs
│   └── main.rs
└── tests/
    └── integration_test.rs
```

### Ruby

```bash
spikard init user_service --lang ruby --dir .
```

Creates:

```text
user_service/
├── Gemfile
├── Steepfile
├── bin/server
├── lib/user_service.rb
├── sig/user_service.rbs
└── spec/
    ├── spec_helper.rb
    └── user_service_spec.rb
```

### PHP

```bash
spikard init UserService --lang php --dir .
```

Creates:

```text
UserService/
├── composer.json
├── phpstan.neon
├── phpunit.xml
├── src/AppController.php
├── bin/server.php
└── tests/AppTest.php
```

### Elixir

```bash
spikard init user_service --lang elixir --dir .
```

Creates:

```text
user_service/
├── mix.exs
├── .formatter.exs
├── lib/user_service.ex
├── lib/user_service/router.ex
├── run.exs
└── test/
    ├── test_helper.exs
    └── user_service_test.exs
```

## Next Steps

After init, the normal flow is:

1. Install dependencies for the target binding.
2. Run the starter app once.
3. Run the starter tests.
4. Edit `api/openapi.yaml` and `spikard.toml`, then run `spikard generate`.

Examples:

```bash
# Python
uv sync
uv run python -m my_api.app
uv run pytest

# TypeScript
pnpm install
pnpm exec tsc --noEmit
pnpm test

# Rust
cargo run
cargo test
```

## Related Docs

- [CLI Usage](../cli/usage.md)
- [Code Generation Guide](../guides/code-generation.md)
