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

/// Title of a tab of the installation page, the coordinate it installs, and what the tab has to say for it.
fn installation_tabs() -> [(&'static str, PackageCoordinate, Vec<String>); 15] {
    let command = |title, coordinate: PackageCoordinate| (title, coordinate, vec![coordinate.install_instruction()]);
    let manifest = |title, coordinate: PackageCoordinate, entry: fn(&str) -> String| {
        (title, coordinate, vec![entry(coordinate.package)])
    };
    let (java_group, java_artifact) = coordinates::JAVA.package.split_once(':').expect("group and artifact");
    [
        command("Python", coordinates::PYTHON),
        command("TypeScript / Node", coordinates::TYPESCRIPT),
        command("Ruby", coordinates::RUBY),
        command("PHP", coordinates::PHP),
        manifest("Elixir", coordinates::ELIXIR, |package| format!("{{:{package},")),
        command("Go", coordinates::GO),
        (
            "Java",
            coordinates::JAVA,
            vec![
                format!("<groupId>{java_group}</groupId>"),
                format!("<artifactId>{java_artifact}</artifactId>"),
            ],
        ),
        command("C#", coordinates::CSHARP),
        manifest("Kotlin", coordinates::KOTLIN, |package| {
            format!("implementation(\"{package}")
        }),
        manifest("Dart", coordinates::DART, |package| format!("{package}:")),
        // The entry names the repository. The product has the name of the package.
        manifest("Swift", coordinates::SWIFT, |_| {
            ".package(url: \"https://github.com/Goldziher/spikard.git\"".to_string()
        }),
        manifest("Zig", coordinates::ZIG, |package| format!("zig fetch --save={package}")),
        manifest("C", coordinates::FFI, ToString::to_string),
        command("WebAssembly", coordinates::WASM),
        command("Rust", coordinates::RUST),
    ]
}

/// The page with the placeholders filled in that stand for the package names of `alef.toml`, if it has any.
fn with_packages(page: &str) -> String {
    coordinates::BINDINGS
        .iter()
        .chain([&coordinates::RUST])
        .fold(page.to_string(), |page, coordinate| {
            let key = if coordinate.id == "typescript" {
                "node"
            } else {
                coordinate.id
            };
            page.replace(&format!("{{{{ package.{key} }}}}"), coordinate.package)
        })
}

/// Content of the tab `title`, up to the first line that is not indented.
fn tab<'a>(page: &'a str, title: &str) -> Option<&'a str> {
    let (_, rest) = page.split_once(&format!("=== \"{title}\"\n"))?;
    let end = rest
        .match_indices('\n')
        .map(|(index, _)| index + 1)
        .find(|&start| !rest[start..].starts_with([' ', '\n']));
    Some(&rest[..end.unwrap_or(rest.len())])
}

/// Whether `text` contains `name` and not only a longer name that contains it.
fn contains_name(text: &str, name: &str) -> bool {
    let continues = |character: char| character.is_alphanumeric() || matches!(character, '-' | '_' | '/');
    text.match_indices(name)
        .any(|(start, _)| !text[..start].ends_with(continues) && !text[start + name.len()..].starts_with(continues))
}

/// Titles of the tabs that are missing or install something else.
fn wrong_tabs(page: &str) -> Vec<&'static str> {
    installation_tabs()
        .into_iter()
        .filter(|(title, _, expected)| {
            tab(page, title).is_none_or(|tab| !expected.iter().all(|name| contains_name(tab, name)))
        })
        .map(|(title, ..)| title)
        .collect()
}

fn installation_page() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/getting-started/installation.md");
    with_packages(&std::fs::read_to_string(path).expect("read the installation page"))
}

#[test]
fn every_tab_of_the_installation_page_installs_its_package() {
    let covered: BTreeSet<&str> = installation_tabs().map(|(_, coordinate, _)| coordinate.id).into();
    let published: BTreeSet<&str> = coordinates::BINDINGS
        .iter()
        .chain([&coordinates::RUST])
        .map(|coordinate| coordinate.id)
        .collect();
    assert_eq!(covered, published);

    let page = installation_page();
    assert_eq!(wrong_tabs(&page), Vec::<&str>::new());
}

/// The packages share names, so every tab has to be checked on its own.
#[test]
fn a_wrong_tab_of_the_installation_page_is_found() {
    let page = installation_page();
    for (title, _, expected) in installation_tabs() {
        let header = format!("=== \"{title}\"\n");
        assert_eq!(wrong_tabs(&page.replace(&header, "=== \"Other\"\n")), [title]);

        let content = tab(&page, title).expect("the tab");
        for name in expected {
            let wrong = content.replace(&name, &format!("{name}-other"));
            let page = page.replace(&format!("{header}{content}"), &format!("{header}{wrong}"));
            assert_eq!(wrong_tabs(&page), [title], "{name}");
        }
    }
}

#[test]
fn a_name_is_not_found_in_a_longer_one() {
    assert!(contains_name("go get example.com/a/b\n", "example.com/a/b"));
    assert!(!contains_name("go get example.com/a\n", "example.com/a/b"));
    assert!(!contains_name("go get example.com/a/b\n", "example.com/a"));
    assert!(!contains_name("implementation(\"dev.a:b-kotlin:1\")", "dev.a:b"));
}

#[test]
fn package_placeholders_are_filled_in() {
    assert_eq!(with_packages("pnpm add {{ package.node }}"), "pnpm add @spikard/node");
}
