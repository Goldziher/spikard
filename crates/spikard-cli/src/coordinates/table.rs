// Generated from alef.toml by crates/spikard-cli/scripts/generate_coordinates.py; do not edit.

use super::{PackageCoordinate, SupportTier};

/// The Rust crate.
pub const RUST: PackageCoordinate = PackageCoordinate {
    id: "rust",
    name: "Rust",
    registry: "crates.io",
    package: "spikard",
    install: "cargo add spikard",
    tier: None,
};

/// The Python binding.
pub const PYTHON: PackageCoordinate = PackageCoordinate {
    id: "python",
    name: "Python",
    registry: "PyPI",
    package: "spikard",
    install: "pip install spikard",
    tier: Some(SupportTier::Stable),
};

/// The TypeScript binding.
pub const TYPESCRIPT: PackageCoordinate = PackageCoordinate {
    id: "typescript",
    name: "TypeScript",
    registry: "npm",
    package: "@spikard/node",
    install: "pnpm add @spikard/node",
    tier: Some(SupportTier::Stable),
};

/// The Ruby binding.
pub const RUBY: PackageCoordinate = PackageCoordinate {
    id: "ruby",
    name: "Ruby",
    registry: "RubyGems",
    package: "spikard",
    install: "gem install spikard",
    tier: Some(SupportTier::Stable),
};

/// The PHP binding.
pub const PHP: PackageCoordinate = PackageCoordinate {
    id: "php",
    name: "PHP",
    registry: "Packagist",
    package: "goldziher/spikard",
    install: "composer require goldziher/spikard",
    tier: Some(SupportTier::Preview),
};

/// The Elixir binding.
pub const ELIXIR: PackageCoordinate = PackageCoordinate {
    id: "elixir",
    name: "Elixir",
    registry: "Hex",
    package: "spikard",
    install: r#"add {:spikard, "~> {version}"} to deps in mix.exs, then run mix deps.get"#,
    tier: Some(SupportTier::Preview),
};

/// The Go binding.
pub const GO: PackageCoordinate = PackageCoordinate {
    id: "go",
    name: "Go",
    registry: "Go modules",
    package: "github.com/Goldziher/spikard/packages/go",
    install: "go get github.com/Goldziher/spikard/packages/go",
    tier: Some(SupportTier::Preview),
};

/// The Java binding.
pub const JAVA: PackageCoordinate = PackageCoordinate {
    id: "java",
    name: "Java",
    registry: "Maven Central",
    package: "dev.spikard:spikard",
    install: r#"add implementation("dev.spikard:spikard:{version}") to the Gradle dependencies"#,
    tier: Some(SupportTier::Preview),
};

/// The Kotlin binding.
pub const KOTLIN: PackageCoordinate = PackageCoordinate {
    id: "kotlin",
    name: "Kotlin",
    registry: "Maven Central",
    package: "dev.spikard:spikard-kotlin",
    install: r#"add implementation("dev.spikard:spikard-kotlin:{version}") to the Gradle dependencies"#,
    tier: Some(SupportTier::Preview),
};

/// The C# binding.
pub const CSHARP: PackageCoordinate = PackageCoordinate {
    id: "csharp",
    name: "C#",
    registry: "NuGet",
    package: "Spikard",
    install: "dotnet add package Spikard",
    tier: Some(SupportTier::Preview),
};

/// The C FFI binding.
pub const FFI: PackageCoordinate = PackageCoordinate {
    id: "ffi",
    name: "C FFI",
    registry: "GitHub Releases",
    package: "spikard-ffi",
    install: "download spikard-c-ffi-{version}-<platform>.tar.gz from https://github.com/Goldziher/spikard/releases/download/v{version}",
    tier: Some(SupportTier::Preview),
};

/// The Swift binding.
pub const SWIFT: PackageCoordinate = PackageCoordinate {
    id: "swift",
    name: "Swift",
    registry: "Swift Package Manager",
    package: "Spikard",
    install: "swift package add-dependency https://github.com/Goldziher/spikard --from {version}",
    tier: Some(SupportTier::Experimental),
};

/// The Dart binding.
pub const DART: PackageCoordinate = PackageCoordinate {
    id: "dart",
    name: "Dart",
    registry: "pub.dev",
    package: "spikard",
    install: "dart pub add spikard",
    tier: Some(SupportTier::Experimental),
};

/// The Zig binding.
pub const ZIG: PackageCoordinate = PackageCoordinate {
    id: "zig",
    name: "Zig",
    registry: "GitHub Releases",
    package: "spikard",
    install: "zig fetch --save https://github.com/Goldziher/spikard/releases/download/v{version}/spikard-zig-v{version}.tar.gz",
    tier: Some(SupportTier::Experimental),
};

/// The WebAssembly binding.
pub const WASM: PackageCoordinate = PackageCoordinate {
    id: "wasm",
    name: "WebAssembly",
    registry: "npm",
    package: "@spikard/node-wasm",
    install: "pnpm add @spikard/node-wasm",
    tier: Some(SupportTier::Experimental),
};

/// Every language binding, ordered by tier.
#[rustfmt::skip]
pub const BINDINGS: [PackageCoordinate; 14] = [
    PYTHON,
    TYPESCRIPT,
    RUBY,
    PHP,
    ELIXIR,
    GO,
    JAVA,
    KOTLIN,
    CSHARP,
    FFI,
    SWIFT,
    DART,
    ZIG,
    WASM,
];
