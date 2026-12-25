<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:75f797e2eacb6111d8975cef0137eecb32fdd7ef58562bd0294a3c44e6c83e26
Source-Hash: blake3:794c727549a5d50094a9288d5f57bee13bc4662978cba98f1d5680930162a4c8
Schema-Version: v1
-->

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
