//! PHP e2e suite against the binding's own server.
//!
//! Files, below `e2e/php/`:
//! - `app_harness.php` registers the routes on `App` and serves them. `bootstrap.php` starts it.
//! - `tests/FixtureTestCase.php` sends the request of a fixture and checks the response.
//! - `tests/{Category}Test.php` has one test per fixture.
//! - `tests/requests.json` holds the requests with what to expect.
//!
//! alef writes `composer.json`, `phpunit.xml`, `bootstrap.php` and `run_tests.php`. It would also write
//! `tests/`, against its mock server; `skip_languages` of `[crates.e2e.call]` in `alef.toml` stops that.

use alef::GeneratedFile;
use alef::core::hash::{self, CommentStyle};
use alef::e2e::config::{DependencyMode, E2eConfig};
use alef::e2e::escape::sanitize_filename;
use alef::e2e::fixture::FixtureGroup;
use anyhow::Result;
use heck::ToUpperCamelCase;
use minijinja::{Environment, context};
use std::path::PathBuf;

use crate::harness::{HarnessRoute, routes_json};
use crate::request::{requests_json, sent};

const LANGUAGE: &str = "php";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "app_harness.php",
        include_str!("../../templates/php/app_harness.php.jinja"),
    ),
    (
        "FixtureTestCase.php",
        include_str!("../../templates/php/FixtureTestCase.php.jinja"),
    ),
    (
        "CategoryTest.php",
        include_str!("../../templates/php/CategoryTest.php.jinja"),
    ),
];

/// Build the private template environment holding the PHP templates.
fn make_env() -> Result<Environment<'static>> {
    let mut env = Environment::new();
    env.set_syntax(
        minijinja::syntax::SyntaxConfig::builder()
            .trim_blocks(true)
            .lstrip_blocks(true)
            .keep_trailing_newline(true)
            .build()?,
    );
    for (name, template) in TEMPLATES {
        env.add_template(name, template)?;
    }
    Ok(env)
}

/// The namespace of the package, such as `Spikard`. The classes of the extension are in `Php` below it.
fn app_namespace(e2e_config: &E2eConfig) -> String {
    e2e_config.harness.imports.first().map_or_else(
        || "App".to_owned(),
        |module| {
            module
                .split('_')
                .map(str::to_upper_camel_case)
                .collect::<Vec<_>>()
                .join("\\")
        },
    )
}

/// The file that makes the app class available, relative to the harness.
///
/// The suite of the repository loads the package as a user does, through the autoloader that Composer
/// writes from the package's own `composer.json`. A test app installs the published extension with PIE,
/// which brings no Composer package, so it takes the class from the repository.
fn package_entry(e2e_config: &E2eConfig, pkg_path: &str, app_class: &str) -> String {
    match e2e_config.dep_mode {
        DependencyMode::Local => format!("{pkg_path}/vendor/autoload.php"),
        DependencyMode::Registry => format!("{pkg_path}/src/{app_class}.php"),
    }
}

/// Render the script that serves the fixture routes with the binding.
fn render_app_harness(
    env: &Environment<'static>,
    e2e_config: &E2eConfig,
    routes: &[HarnessRoute],
    pkg_path: &str,
) -> Result<String> {
    let harness = &e2e_config.harness;
    let app_namespace = app_namespace(e2e_config);
    let extension_namespace = format!("{app_namespace}\\Php");
    let app_class = harness.app_class_for_lang(LANGUAGE);
    let app_class = app_class.as_deref().unwrap_or("App");
    let run_method = harness.run_method_for_lang(LANGUAGE);
    Ok(env.get_template("app_harness.php")?.render(context! {
        header => hash::header(CommentStyle::DoubleSlash),
        app_class => app_class,
        app_namespace => app_namespace,
        route_builder_import => &extension_namespace,
        route_builder_class => "RouteBuilder",
        // ext-php-rs renames the methods of a `#[php_impl]` block to camelCase. ~keep
        route_builder_schema_setter => harness.body_schema_setter.as_deref().unwrap_or("requestSchemaJson"),
        method_enum_import => &extension_namespace,
        method_enum_class => harness.method_enum.as_deref().unwrap_or("Method"),
        run_method => run_method.as_deref().unwrap_or("run"),
        response_body_field => harness.response_body_field.as_str(),
        host => harness.host.as_str(),
        port => harness.port,
        package_entry => package_entry(e2e_config, pkg_path, app_class),
        routes_json => routes_json(routes),
    })?)
}

/// A description as the text of a one-line doc comment.
fn comment_text(description: &str) -> String {
    description
        .replace("*/", "* /")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Emit the PHP suite. Emits nothing without HTTP fixtures or without a configured harness.
///
/// # Errors
///
/// Returns an error if the routes cannot be planned, see [`crate::harness::routes`], or a template does
/// not render.
pub fn emit(groups: &[FixtureGroup], e2e_config: &E2eConfig) -> Result<Vec<GeneratedFile>> {
    let has_http = groups.iter().flat_map(|g| g.fixtures.iter()).any(|f| f.http.is_some());
    if !has_http || e2e_config.harness.imports.is_empty() {
        return Ok(Vec::new());
    }

    let routes = crate::harness::routes(LANGUAGE, groups, e2e_config)?;
    let pkg_path = e2e_config
        .resolve_package(LANGUAGE)
        .and_then(|package| package.path)
        .unwrap_or_else(|| "../../packages/php".to_owned());
    let env = make_env()?;
    let header = hash::header(CommentStyle::DoubleSlash);
    let namespace = format!("{}\\Php", app_namespace(e2e_config));
    let base = PathBuf::from(e2e_config.effective_output()).join(LANGUAGE);
    let tests = base.join("tests");

    let mut files = vec![
        GeneratedFile {
            path: base.join("app_harness.php"),
            content: render_app_harness(&env, e2e_config, &routes, &pkg_path)?,
            generated_header: true,
        },
        GeneratedFile {
            path: tests.join("requests.json"),
            content: format!("{}\n", requests_json(LANGUAGE, groups)),
            generated_header: false,
        },
        GeneratedFile {
            path: tests.join("FixtureTestCase.php"),
            content: env
                .get_template("FixtureTestCase.php")?
                .render(context! { header => &header, namespace => &namespace })?,
            generated_header: true,
        },
    ];
    let template = env.get_template("CategoryTest.php")?;
    for group in groups {
        let cases: Vec<_> = sent(LANGUAGE, group)
            .map(|(fixture, _)| {
                context! {
                    id => &fixture.id,
                    name => sanitize_filename(&fixture.id),
                    description => comment_text(&fixture.description),
                }
            })
            .collect();
        if cases.is_empty() {
            continue;
        }
        let class_name = format!("{}Test", sanitize_filename(&group.category).to_upper_camel_case());
        files.push(GeneratedFile {
            path: tests.join(format!("{class_name}.php")),
            content: template.render(context! {
                header => &header,
                namespace => &namespace,
                category => &group.category,
                class_name => &class_name,
                tests => cases,
            })?,
            generated_header: true,
        });
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use alef::e2e::config::DependencyMode;
    use alef::{E2eConfig, GeneratedFile, group_fixtures, load_fixtures};

    use super::{comment_text, emit};

    const PROJECT: &str = include_str!("../../../../e2e/php/composer.json");
    const REGISTRY_PROJECT: &str = include_str!("../../../../test_apps/php/composer.json");
    const ALEF_CONFIG: &str = include_str!("../../../../alef.toml");

    fn files() -> Vec<GeneratedFile> {
        files_in(DependencyMode::Local)
    }

    fn files_in(dep_mode: DependencyMode) -> Vec<GeneratedFile> {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
        let groups = group_fixtures(&load_fixtures(&fixtures).unwrap());
        let mut config = E2eConfig {
            fixtures: fixtures.display().to_string(),
            dep_mode,
            ..E2eConfig::default()
        };
        config.harness.imports = vec!["spikard".to_owned()];
        emit(&groups, &config).unwrap()
    }

    fn file(name: &str) -> String {
        content(files(), name)
    }

    fn content(files: Vec<GeneratedFile>, name: &str) -> String {
        let path = Path::new("php").join(name);
        files
            .into_iter()
            .find(|file| file.path.ends_with(&path))
            .unwrap()
            .content
    }

    #[test]
    fn a_test_without_a_server_address_fails_at_setup() {
        let code = file("tests/FixtureTestCase.php");
        let (_, setup) = code.split_once("protected function setUp(): void").unwrap();
        let (setup, _) = setup.split_once("function check(").unwrap();
        assert!(setup.contains("getenv('SUT_URL')"));
        assert!(setup.contains("throw new RuntimeException('SUT_URL is not set"));
    }

    #[test]
    fn no_test_file_names_another_server() {
        let tests: Vec<_> = files()
            .into_iter()
            .filter(|file| file.path.parent().is_some_and(|parent| parent.ends_with("php/tests")))
            .filter(|file| file.path.extension().is_some_and(|extension| extension == "php"))
            .collect();
        assert!(tests.len() > 30, "{}", tests.len());
        for file in tests {
            for fallback in ["MOCK_SERVER_URL", "localhost", "127.0.0.1", "markTestSkipped"] {
                assert!(!file.content.contains(fallback), "{}: {fallback}", file.path.display());
            }
        }
    }

    #[test]
    fn a_header_value_is_compared_as_a_whole() {
        let code = file("tests/FixtureTestCase.php");
        let (_, check) = code.split_once("function checkHeader(").unwrap();
        let (check, _) = check.split_once("function checkBody(").unwrap();
        let (_, fallback) = check.split_once("default => ").unwrap();
        assert!(fallback.starts_with("self::assertSame("), "{fallback}");
        for partial in ["assertStringContains", "assertStringStartsWith", "str_contains($actual"] {
            assert!(!check.contains(partial), "checkHeader() uses `{partial}`");
        }
    }

    #[test]
    fn every_fixture_with_a_request_has_one_test() {
        let requests: serde_json::Value = serde_json::from_str(&file("tests/requests.json")).unwrap();
        let requests = requests.as_object().unwrap();
        assert!(requests.len() > 500, "{}", requests.len());
        let code: String = files()
            .into_iter()
            .filter(|file| file.path.to_string_lossy().ends_with("Test.php"))
            .map(|file| file.content)
            .collect();
        for id in requests.keys() {
            assert_eq!(code.matches(&format!("$this->check('{id}');")).count(), 1, "{id}");
        }
        assert_eq!(code.matches("public function test_").count(), requests.len());

        let limited = &requests["rate_limit_exceeded_returns_429"];
        assert_eq!(limited["warmup"], 1);
        assert_eq!(limited["status"], 429);
    }

    #[test]
    fn alef_leaves_the_tests_to_this_module() {
        let (_, call) = ALEF_CONFIG.split_once("\n[crates.e2e.call]\n").unwrap();
        let call = call.split("\n[").next().unwrap();
        let skipped = call.lines().find(|line| line.starts_with("skip_languages = ")).unwrap();
        assert!(skipped.contains("\"php\""), "{skipped}");
    }

    #[test]
    fn the_projects_autoload_the_namespace_of_the_tests() {
        assert!(file("tests/FixtureTestCase.php").contains("\nnamespace Spikard\\Php\\E2e;\n"));
        for project in [PROJECT, REGISTRY_PROJECT] {
            assert!(project.contains(r#""Spikard\\Php\\E2e\\": "tests/""#));
        }
    }

    #[test]
    fn the_harness_loads_the_package_through_composer() {
        let local = file("app_harness.php");
        assert!(local.contains("__DIR__ . '/../../packages/php/vendor/autoload.php'"));
        assert!(!local.contains("/src/"), "the harness reaches into the package");

        let (_, table) = ALEF_CONFIG.split_once("\n[crates.test.php]\n").unwrap();
        let command = table.lines().find(|line| line.starts_with("e2e = ")).unwrap();
        let install = command
            .find("composer install --working-dir=../../packages/php")
            .unwrap();
        assert!(install < command.find("run php --").unwrap());
    }

    /// No published Composer package brings `Spikard\App`, so a test app pairs the published extension
    /// with the class of the current tree.
    #[test]
    fn the_test_app_takes_the_app_class_from_the_repository() {
        let registry = content(files_in(DependencyMode::Registry), "app_harness.php");
        assert!(registry.contains("__DIR__ . '/../../packages/php/src/App.php'"));
    }

    #[test]
    fn the_harness_announces_its_address_after_the_server_listens() {
        let code = file("app_harness.php");
        let (_, supervisor) = code.split_once("function supervise(").unwrap();
        let connected = supervisor.find("stream_socket_client(").unwrap();
        let announced = supervisor.find("echo \"Harness listening on").unwrap();
        let waits = supervisor.find("stream_get_contents(STDIN)").unwrap();
        assert!(connected < announced && announced < waits);
        assert_eq!(code.matches("Harness listening on").count(), 1);
    }

    #[test]
    fn a_description_cannot_close_its_comment() {
        assert_eq!(comment_text("Accept */*\n  is allowed"), "Accept * /* is allowed");
    }
}
