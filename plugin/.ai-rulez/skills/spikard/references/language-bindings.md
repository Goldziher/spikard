# Language Bindings

The bindings wrap one Rust core. Spikard is pre-1.0. The project plans to guarantee the full feature set at 1.0.0 for Python, TypeScript/Node and Ruby first, so prefer those for new work.

| Language | Install |
| --- | --- |
| Python | `pip install spikard` |
| TypeScript | `pnpm add @spikard/node` |
| Ruby | `gem install spikard` |
| PHP | `composer require goldziher/spikard` |
| Elixir | Add `spikard` from Hex to `mix.exs`, then run `mix deps.get` |
| Rust | `cargo add spikard` |

These are the languages the code generators target. Installing a binding does not install the `spikard` command.

DTO styles, as spelled by `--dto`:

- Python: `dataclass` or `msgspec`
- TypeScript: `zod`
- Ruby: `dry-schema`
- Rust: `serde`
- PHP: `readonly-class`
