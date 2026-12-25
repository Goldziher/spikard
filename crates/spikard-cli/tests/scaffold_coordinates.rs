//! Every scaffolded manifest must depend on the package named in the coordinates table.

use spikard_cli::codegen::TargetLanguage;
use spikard_cli::coordinates::{self, PACKAGE_VERSION, PackageCoordinate};
use spikard_cli::init::{InitEngine, InitRequest};
use std::path::Path;
use tempfile::tempdir;

/// Language, manifest file, expected dependency line for a package, coordinate.
type Case = (TargetLanguage, &'static str, fn(&str) -> String, PackageCoordinate);

const CASES: [Case; 6] = [
    (
        TargetLanguage::Python,
        "pyproject.toml",
        |package| format!("\"{package}>={PACKAGE_VERSION}\","),
        coordinates::PYTHON,
    ),
    (
        TargetLanguage::TypeScript,
        "package.json",
        |package| format!("\"{package}\": \"^{PACKAGE_VERSION}\""),
        coordinates::TYPESCRIPT,
    ),
    (
        TargetLanguage::Rust,
        "Cargo.toml",
        |package| format!("{package} = \"{PACKAGE_VERSION}\""),
        coordinates::RUST,
    ),
    (
        TargetLanguage::Ruby,
        "Gemfile",
        |package| format!("gem \"{package}\", \"~> {PACKAGE_VERSION}\""),
        coordinates::RUBY,
    ),
    (
        TargetLanguage::Php,
        "composer.json",
        |package| format!("\"{package}\": \"^{PACKAGE_VERSION}\""),
        coordinates::PHP,
    ),
    (
        TargetLanguage::Elixir,
        "mix.exs",
        |package| format!("{{:{package}, \"~> {PACKAGE_VERSION}\"}},"),
        coordinates::ELIXIR,
    ),
];

#[test]
fn scaffolded_manifests_depend_on_the_published_package() {
    let workdir = tempdir().expect("temp dir");
    for (language, manifest, dependency, coordinate) in CASES {
        let project_dir = workdir.path().join(coordinate.id);
        InitEngine::execute(InitRequest {
            project_name: "demo".to_string(),
            language,
            project_dir: project_dir.clone(),
            schema_path: None,
        })
        .expect("scaffold the project");

        let content = std::fs::read_to_string(project_dir.join(manifest)).expect("read manifest");
        let expected = dependency(coordinate.package);
        let dependencies: Vec<&str> = content
            .lines()
            .map(str::trim)
            .filter(|line| *line == expected)
            .collect();
        assert_eq!(
            dependencies.len(),
            1,
            "{manifest} should contain `{expected}`:\n{content}"
        );
    }
}

/// The scaffold sources take the package name from the table instead of spelling it out.
#[test]
fn scaffold_sources_contain_no_package_name() {
    const FORBIDDEN: [&str; 7] = [
        "@spikard/",
        "goldziher/spikard\"",
        "spikard/spikard",
        "spikard-http =",
        "\"spikard>=",
        "gem \"spikard\"",
        "{:spikard,",
    ];

    let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/init");
    let mut scanned = 0;
    for entry in std::fs::read_dir(sources).expect("read src/init") {
        let path = entry.expect("directory entry").path();
        let source = std::fs::read_to_string(&path).expect("read source");
        for literal in FORBIDDEN {
            assert!(!source.contains(literal), "{} contains {literal}", path.display());
        }
        scanned += 1;
    }
    assert!(scanned >= CASES.len(), "scanned only {scanned} files");
}
