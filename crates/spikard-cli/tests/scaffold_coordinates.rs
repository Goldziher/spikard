//! The scaffolded manifests, `spikard features` and the installation page name the packages of the
//! coordinates table.

use serde_json::Value;
use spikard_cli::codegen::TargetLanguage;
use spikard_cli::coordinates::{self, PACKAGE_VERSION, PackageCoordinate};
use spikard_cli::init::{InitEngine, InitRequest};
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;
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
            schema: None,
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

#[test]
fn features_report_every_binding_of_the_table() {
    let output = Command::new(env!("CARGO_BIN_EXE_spikard"))
        .args(["features", "--format", "json"])
        .output()
        .expect("spikard should start");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let features: Value = serde_json::from_slice(&output.stdout).expect("stdout is one JSON document");

    let bindings = features["language_bindings"].as_array().expect("a list of bindings");
    assert_eq!(bindings.len(), 14);
    for (reported, coordinate) in bindings.iter().zip(coordinates::BINDINGS) {
        assert_eq!(reported["id"], coordinate.id);
        assert_eq!(reported["package"], coordinate.package, "{}", coordinate.id);
        assert_eq!(reported["registry"], coordinate.registry, "{}", coordinate.id);
        assert_eq!(
            reported["install"],
            coordinate.install_instruction(),
            "{}",
            coordinate.id
        );
    }

    let with_generator: BTreeSet<&str> = bindings
        .iter()
        .chain([&features["core"]])
        .filter(|language| language["has_generator"] == true)
        .filter_map(|language| language["id"].as_str())
        .collect();
    assert_eq!(
        with_generator,
        BTreeSet::from(CASES.map(|(.., coordinate)| coordinate.id))
    );
}

/// Whether `page` names `package` and not only a longer name that contains it.
fn names_package(page: &str, package: &str) -> bool {
    let continues = |character: char| character.is_alphanumeric() || matches!(character, '-' | '_' | '/');
    let as_text = page
        .match_indices(package)
        .any(|(start, _)| !page[..start].ends_with(continues) && !page[start + package.len()..].starts_with(continues));
    let as_xml = package.split_once(':').is_some_and(|(group, artifact)| {
        page.contains(&format!("<groupId>{group}</groupId>"))
            && page.contains(&format!("<artifactId>{artifact}</artifactId>"))
    });
    as_text || as_xml
}

#[test]
fn the_installation_page_names_every_package_of_the_table() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/getting-started/installation.md");
    let page = std::fs::read_to_string(path).expect("read the installation page");
    let missing: Vec<&str> = coordinates::BINDINGS
        .iter()
        .chain([&coordinates::RUST])
        .map(|coordinate| coordinate.package)
        .filter(|package| !names_package(&page, package))
        .collect();
    assert!(
        missing.is_empty(),
        "docs/getting-started/installation.md does not name {missing:?}"
    );
}

#[test]
fn a_package_is_named_only_by_its_whole_coordinate() {
    assert!(names_package("go get example.com/a/b\n", "example.com/a/b"));
    assert!(!names_package("go get example.com/a\n", "example.com/a/b"));
    assert!(!names_package("go get example.com/a/b\n", "example.com/a"));
    assert!(!names_package("implementation(\"dev.a:b-kotlin:1\")", "dev.a:b"));
    let xml = "<groupId>dev.a</groupId>\n<artifactId>b</artifactId>";
    assert!(names_package(xml, "dev.a:b") && !names_package(xml, "dev.a:b-kotlin"));
}
