# Platform support

<!-- Generated from platforms.toml by scripts/ci/release/check_platforms.py --write-docs. DO NOT EDIT. -->

This page lists the platforms each release has prebuilt packages for. A release fails when one of them is
missing. On any other platform, build from source.

## Prebuilt packages

| Platform | Python | TypeScript / Node | Ruby | PHP | Elixir | Go | Java | C# | C | Dart | CLI |
| --- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| Linux x86_64 (glibc) | yes | yes | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| Linux aarch64 (glibc) | yes | yes | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| Linux x86_64 (musl) | yes | yes | yes | - | - | - | - | - | - | - | - |
| Linux aarch64 (musl) | yes | yes | yes | - | - | - | - | - | - | - | - |
| macOS arm64 | yes | yes | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| Windows x86_64 | yes | yes | yes | - | yes | yes | yes | yes | yes | yes | yes |
| macOS x86_64, best effort | - | - | - | - | - | - | - | yes | - | - | - |
| Windows arm64, best effort | - | yes | - | - | - | - | - | yes | - | - | - |

## Oldest glibc

| glibc | Linux glibc packages that need it |
| --- | --- |
| 2.17 | Python, TypeScript / Node |
| 2.28 | Go, Java, C#, C, CLI |
| 2.36 | Ruby |
| 2.39 | PHP, Elixir, Dart |

## Language versions

| Binding | Tier | Versions |
| --- | --- | --- |
| Python | 1 | 3.11, 3.12, 3.13, 3.14 |
| TypeScript / Node | 1 | 22, 24 |
| Ruby | 1 | 3.3, 3.4, 4.0 |
| PHP | 2 | 8.3, 8.4, 8.5 |
| Elixir | 2 | 1.17, 1.18 |
| Go | 2 | 1.27 |
| Java | 2 | 25 |
| C# | 2 | 10.0 |
| Dart | 3 | 3.13 |

## Notes

- **Ruby**: The platform gems hold a Ruby 4.0 extension. Ruby 3.3 and 3.4 install the source gem, which needs Rust.
- **PHP** has no Windows x86_64 package: ext-php-rs needs the unstable `abi_vectorcall` Rust feature on Windows.
