#![allow(
    clippy::needless_raw_string_hashes,
    clippy::too_many_arguments,
    clippy::similar_names,
    clippy::doc_markdown,
    clippy::uninlined_format_args,
    clippy::redundant_clone,
    reason = "Test file with many GraphQL schemas and test parameters"
)]

//! Comprehensive integration tests for the `spikard init` command.
//!
//! These tests verify that the project initialization workflow correctly scaffolds
//! projects in all supported languages (Python, TypeScript, Rust, Ruby, PHP) with
//! proper file structure, content validation, and error handling.

use spikard_cli::codegen::TargetLanguage;
use spikard_cli::init::{InitEngine, InitRequest};
use tempfile::TempDir;

#[test]
fn test_init_python_creates_all_files() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("my_api");

    let request = InitRequest {
        project_name: "my_api".to_string(),
        language: TargetLanguage::Python,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let response = InitEngine::execute(request)?;

    assert!(!response.files_created.is_empty(), "Should create files");
    assert!(!response.next_steps.is_empty(), "Should have next steps");

    assert!(project_dir.join("pyproject.toml").exists());
    assert!(project_dir.join("README.md").exists());
    assert!(project_dir.join(".gitignore").exists());
    assert!(project_dir.join("src/my_api/__init__.py").exists());
    assert!(project_dir.join("src/my_api/app.py").exists());
    assert!(project_dir.join("tests/test_app.py").exists());

    Ok(())
}

#[test]
fn test_init_python_pyproject_toml_content() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("test_proj");

    let request = InitRequest {
        project_name: "test_proj".to_string(),
        language: TargetLanguage::Python,
        project_dir: project_dir.clone(),
        schema: None,
    };

    InitEngine::execute(request)?;

    let pyproject_path = project_dir.join("pyproject.toml");
    let content = std::fs::read_to_string(&pyproject_path)?;

    assert!(content.contains("[project]"));
    assert!(content.contains("name = \"test_proj\""));
    assert!(content.contains("version = \"0.1.0\""));
    assert!(content.contains("requires-python = \">=3.11\""));
    assert!(content.contains("spikard"));
    assert!(content.contains("pytest"));
    assert!(content.contains("pyrefly"));
    assert!(content.contains("ruff"));

    Ok(())
}

#[test]
fn test_init_python_with_underscores_in_name() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("api_service");

    let request = InitRequest {
        project_name: "api_service".to_string(),
        language: TargetLanguage::Python,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let response = InitEngine::execute(request)?;

    assert!(!response.files_created.is_empty());
    assert!(project_dir.join("src/api_service/__init__.py").exists());
    assert!(project_dir.join("src/api_service/app.py").exists());

    let pyproject_content = std::fs::read_to_string(project_dir.join("pyproject.toml"))?;
    assert!(pyproject_content.contains("name = \"api_service\""));

    Ok(())
}

#[test]
fn test_init_python_app_module_content() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("health_api");

    let request = InitRequest {
        project_name: "health_api".to_string(),
        language: TargetLanguage::Python,
        project_dir: project_dir.clone(),
        schema: None,
    };

    InitEngine::execute(request)?;

    let app_path = project_dir.join("src/health_api/app.py");
    let content = std::fs::read_to_string(&app_path)?;

    assert!(content.contains("from spikard import App, ServerConfig\n"));
    assert!(content.contains("app = App(ServerConfig("));
    assert!(content.contains("    app.run()\n"));
    assert!(content.contains("@app.get(\"/health\")"));
    assert!(content.contains("async def health"));

    Ok(())
}

#[test]
fn test_init_python_next_steps() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("next_step_test");

    let request = InitRequest {
        project_name: "next_step_test".to_string(),
        language: TargetLanguage::Python,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let response = InitEngine::execute(request)?;

    assert!(response.next_steps.len() >= 2);
    assert!(response.next_steps[0].contains("cd next_step_test"));

    Ok(())
}

#[test]
fn test_init_typescript_creates_all_files() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("my-api");

    let request = InitRequest {
        project_name: "my-api".to_string(),
        language: TargetLanguage::TypeScript,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let response = InitEngine::execute(request)?;

    assert!(response.files_created.len() >= 8);
    assert!(project_dir.join("package.json").exists());
    assert!(project_dir.join("pnpm-workspace.yaml").exists());
    assert!(project_dir.join("tsconfig.json").exists());
    assert!(project_dir.join("vitest.config.ts").exists());
    assert!(project_dir.join(".gitignore").exists());
    assert!(project_dir.join("README.md").exists());
    assert!(project_dir.join("src/app.ts").exists());
    assert!(project_dir.join("src/server.ts").exists());
    assert!(project_dir.join("tests/app.spec.ts").exists());

    Ok(())
}

#[test]
fn test_init_typescript_package_json_content() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("test-service");

    let request = InitRequest {
        project_name: "test-service".to_string(),
        language: TargetLanguage::TypeScript,
        project_dir: project_dir.clone(),
        schema: None,
    };

    InitEngine::execute(request)?;

    let package_json_path = project_dir.join("package.json");
    let content = std::fs::read_to_string(&package_json_path)?;

    assert!(content.contains("\"name\"") && content.contains("test-service"));
    assert!(content.contains("\"version\": \"0.0.1\"") || content.contains("\"version\""));
    assert!(content.contains("\"type\": \"module\""));
    assert!(content.contains("dev") && content.contains("tsx"));
    assert!(content.contains("build") && content.contains("tsc"));
    assert!(content.contains("test") && content.contains("vitest"));

    Ok(())
}

#[test]
fn test_init_typescript_tsconfig_content() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("ts-app");

    let request = InitRequest {
        project_name: "ts-app".to_string(),
        language: TargetLanguage::TypeScript,
        project_dir: project_dir.clone(),
        schema: None,
    };

    InitEngine::execute(request)?;

    let tsconfig_path = project_dir.join("tsconfig.json");
    let content = std::fs::read_to_string(&tsconfig_path)?;

    assert!(content.contains("strict"));
    assert!(content.contains("moduleResolution"));
    assert!(content.contains("target"));

    Ok(())
}

#[test]
fn test_init_typescript_app_module_content() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("ts-server");

    let request = InitRequest {
        project_name: "ts-server".to_string(),
        language: TargetLanguage::TypeScript,
        project_dir: project_dir.clone(),
        schema: None,
    };

    InitEngine::execute(request)?;

    let app_path = project_dir.join("src/app.ts");
    let content = std::fs::read_to_string(&app_path)?;

    assert!(content.contains("import"));
    assert!(content.contains("export const app = new App()"));
    assert!(!content.contains("app.run("));

    Ok(())
}

#[test]
fn test_init_typescript_next_steps() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("ts-steps");

    let request = InitRequest {
        project_name: "ts-steps".to_string(),
        language: TargetLanguage::TypeScript,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let response = InitEngine::execute(request)?;

    assert!(response.next_steps.len() >= 2);
    assert!(response.next_steps[0].contains("cd ts-steps"));
    assert!(response.next_steps.iter().any(|s| s.contains("pnpm")));

    Ok(())
}

#[test]
fn test_init_typescript_with_valid_kebab_case() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("my-api");

    let request = InitRequest {
        project_name: "my-api".to_string(),
        language: TargetLanguage::TypeScript,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let response = InitEngine::execute(request)?;

    let package_json = std::fs::read_to_string(project_dir.join("package.json"))?;
    assert!(package_json.contains("my-api"));

    assert!(response.next_steps[0].contains("my-api"));

    Ok(())
}

#[test]
fn test_init_rust_creates_all_files() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("my_app");

    let request = InitRequest {
        project_name: "my_app".to_string(),
        language: TargetLanguage::Rust,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let response = InitEngine::execute(request)?;

    assert!(response.files_created.len() >= 6);

    assert!(project_dir.join("Cargo.toml").exists());
    assert!(project_dir.join("src/main.rs").exists());
    assert!(project_dir.join("src/lib.rs").exists());
    assert!(project_dir.join("tests/integration_test.rs").exists());
    assert!(project_dir.join(".gitignore").exists());
    assert!(project_dir.join("README.md").exists());

    Ok(())
}

#[test]
fn test_init_rust_cargo_toml_content() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("rust_service");

    let request = InitRequest {
        project_name: "rust_service".to_string(),
        language: TargetLanguage::Rust,
        project_dir: project_dir.clone(),
        schema: None,
    };

    InitEngine::execute(request)?;

    let cargo_toml_path = project_dir.join("Cargo.toml");
    let content = std::fs::read_to_string(&cargo_toml_path)?;

    assert!(content.contains("[package]"));
    assert!(content.contains("name = \"rust-service\"") || content.contains("name = \"rust_service\""));
    assert!(content.contains("version = \"0.1.0\""));
    assert!(content.contains("edition = \"2024\""));
    assert!(content.contains("[dependencies]"));
    assert!(content.contains("spikard"));

    Ok(())
}

#[test]
fn test_init_rust_main_rs_content() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("rust_app");

    let request = InitRequest {
        project_name: "rust_app".to_string(),
        language: TargetLanguage::Rust,
        project_dir: project_dir.clone(),
        schema: None,
    };

    InitEngine::execute(request)?;

    let main_rs_path = project_dir.join("src/main.rs");
    let content = std::fs::read_to_string(&main_rs_path)?;

    assert!(content.contains("fn main"));
    assert!(content.contains("#[tokio::main]") || content.contains("async fn main"));

    Ok(())
}

#[test]
fn test_init_rust_lib_rs_content() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("rust_lib");

    let request = InitRequest {
        project_name: "rust_lib".to_string(),
        language: TargetLanguage::Rust,
        project_dir: project_dir.clone(),
        schema: None,
    };

    InitEngine::execute(request)?;

    let lib_rs_path = project_dir.join("src/lib.rs");
    let content = std::fs::read_to_string(&lib_rs_path)?;

    assert!(!content.is_empty());

    Ok(())
}

#[test]
fn test_init_rust_next_steps() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("rust_steps");

    let request = InitRequest {
        project_name: "rust_steps".to_string(),
        language: TargetLanguage::Rust,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let response = InitEngine::execute(request)?;

    assert!(response.next_steps.len() >= 3);
    assert!(response.next_steps[0].contains("cd rust_steps"));
    assert!(response.next_steps.iter().any(|s| s.contains("cargo test")));
    assert!(response.next_steps.iter().any(|s| s.contains("cargo run")));

    Ok(())
}

#[test]
fn test_init_ruby_creates_all_files() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("my_api");

    let request = InitRequest {
        project_name: "my_api".to_string(),
        language: TargetLanguage::Ruby,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let response = InitEngine::execute(request)?;

    assert!(response.files_created.len() >= 11);
    assert!(project_dir.join("Gemfile").exists());
    assert!(project_dir.join(".gitignore").exists());
    assert!(project_dir.join("README.md").exists());
    assert!(project_dir.join("bin/server").exists());
    assert!(project_dir.join("lib/my_api.rb").exists());
    assert!(project_dir.join("sig/my_api.rbs").exists());
    assert!(project_dir.join("spec/my_api_spec.rb").exists());
    assert!(project_dir.join("spec/spec_helper.rb").exists());
    assert!(project_dir.join(".rspec").exists());
    assert!(project_dir.join("Rakefile").exists());
    let steepfile = std::fs::read_to_string(project_dir.join("Steepfile"))?;
    assert!(steepfile.contains("target :lib"));
    assert!(steepfile.contains("check \"lib\""));
    assert!(steepfile.contains("signature \"sig\""));
    assert!(steepfile.contains("library \"spikard\""));

    Ok(())
}

#[test]
fn test_init_ruby_starter_passes_steep() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("my_api");

    InitEngine::execute(InitRequest {
        project_name: "my_api".to_string(),
        language: TargetLanguage::Ruby,
        project_dir: project_dir.clone(),
        schema: None,
    })?;

    // Exercise the gem signatures from checked Ruby code.
    std::fs::write(
        project_dir.join("lib/extra_routes.rb"),
        r#"require_relative 'my_api'

app = MyApi.build_app
app.config({ port: 8000 })
app.config({ 'host' => '127.0.0.1' })
app.config(Spikard::ServerConfig.new(port: 8000))
app.config('{"port":8000}').head('/head') { |_request| nil }
app.head('/head-standalone', middleware: {}) { |_request| nil }
app.options('/options') { |_request| nil }
app.trace('/trace') { |_request| nil }
app.connect('/connect') { |_request| nil }
app.route('GET', '/default') { |_request| nil }
app.route('POST', '/explicit', body: Hash, middleware: {}) { |_request| nil }
"#,
    )?;

    // The repository's Ruby bundle contains Steep and the matching local gem.
    // Reuse it instead of downloading a possibly unreleased Spikard version.
    let gemfile = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/ruby/Gemfile");
    let output = std::process::Command::new("bundle")
        .args(["exec", "steep", "check", "--jobs", "1"])
        .env("BUNDLE_GEMFILE", gemfile)
        .current_dir(&project_dir)
        .output()?;
    assert!(
        output.status.success(),
        "Steep rejected the generated Ruby starter:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    Ok(())
}

#[test]
fn test_init_ruby_next_steps() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("ruby_steps");

    let request = InitRequest {
        project_name: "ruby_steps".to_string(),
        language: TargetLanguage::Ruby,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let response = InitEngine::execute(request)?;

    assert!(response.next_steps.len() >= 3);
    assert!(response.next_steps[0].contains("cd ruby_steps"));
    assert!(response.next_steps.iter().any(|s| s.contains("bundle install")));
    assert!(
        response
            .next_steps
            .iter()
            .any(|s| s.contains("bundle exec ruby bin/server"))
    );

    Ok(())
}

#[test]
fn test_init_php_creates_all_files() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("my_api");

    let request = InitRequest {
        project_name: "my_api".to_string(),
        language: TargetLanguage::Php,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let response = InitEngine::execute(request)?;

    assert!(response.files_created.len() >= 8);

    assert!(project_dir.join("composer.json").exists());
    assert!(project_dir.join("phpstan.neon").exists());
    assert!(project_dir.join("phpunit.xml").exists());
    assert!(project_dir.join("src/AppController.php").exists());
    assert!(project_dir.join("bin/server.php").exists());
    assert!(project_dir.join("tests/AppTest.php").exists());
    assert!(project_dir.join(".gitignore").exists());
    assert!(project_dir.join("README.md").exists());

    Ok(())
}

#[test]
fn test_init_php_composer_json_content() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("php_service");

    let request = InitRequest {
        project_name: "php_service".to_string(),
        language: TargetLanguage::Php,
        project_dir: project_dir.clone(),
        schema: None,
    };

    InitEngine::execute(request)?;

    let composer_json_path = project_dir.join("composer.json");
    let content = std::fs::read_to_string(&composer_json_path)?;

    assert!(content.contains("\"name\""));
    assert!(content.contains("\"description\""));
    assert!(content.contains("\"require\""));
    assert!(content.contains("\"php\""));
    assert!(content.contains("spikard"));
    assert!(content.contains("\"autoload\""));
    assert!(content.contains("\"psr-4\""));

    Ok(())
}

#[test]
fn test_init_php_app_class_content() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("php_app");

    let request = InitRequest {
        project_name: "php_app".to_string(),
        language: TargetLanguage::Php,
        project_dir: project_dir.clone(),
        schema: None,
    };

    InitEngine::execute(request)?;

    let app_php_path = project_dir.join("src/AppController.php");
    let content = std::fs::read_to_string(&app_php_path)?;

    assert!(content.contains("<?php"));
    assert!(content.contains("declare(strict_types=1)"));
    assert!(content.contains("final class AppController"));
    assert!(content.contains("public function health(): array"));

    let server = std::fs::read_to_string(project_dir.join("bin/server.php"))?;
    assert!(server.contains("use Spikard\\App;"));
    assert!(server.contains("use Spikard\\Php\\ServerConfig;"));
    assert!(server.contains("->get('/health', $controller->health(...))"));

    Ok(())
}

#[test]
fn test_init_php_next_steps() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("php_steps");

    let request = InitRequest {
        project_name: "php_steps".to_string(),
        language: TargetLanguage::Php,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let response = InitEngine::execute(request)?;

    assert!(response.next_steps.len() >= 2);
    assert!(response.next_steps[0].contains("cd php_steps"));
    assert!(response.next_steps.iter().any(|s| s.contains("composer")));
    assert!(response.next_steps.iter().any(|s| s.contains("php bin/server.php")));

    Ok(())
}

#[test]
fn test_init_elixir_creates_real_project_structure() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("hello_elixir");

    let request = InitRequest {
        project_name: "hello_elixir".to_string(),
        language: TargetLanguage::Elixir,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let response = InitEngine::execute(request)?;

    assert!(response.files_created.len() >= 7);
    assert!(project_dir.join("mix.exs").exists());
    assert!(project_dir.join(".formatter.exs").exists());
    assert!(project_dir.join(".gitignore").exists());
    assert!(project_dir.join("lib/hello_elixir.ex").exists());
    assert!(project_dir.join("lib/hello_elixir/router.ex").exists());
    assert!(project_dir.join("test/hello_elixir_test.exs").exists());
    assert!(project_dir.join("test/test_helper.exs").exists());
    assert!(project_dir.join("run.exs").exists());

    Ok(())
}

#[test]
fn test_init_elixir_creates_app_and_router_modules() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("weather_service");

    let request = InitRequest {
        project_name: "weather_service".to_string(),
        language: TargetLanguage::Elixir,
        project_dir: project_dir.clone(),
        schema: None,
    };

    InitEngine::execute(request)?;

    let app_module = std::fs::read_to_string(project_dir.join("lib/weather_service.ex"))?;
    let router_module = std::fs::read_to_string(project_dir.join("lib/weather_service/router.ex"))?;

    assert!(app_module.contains("defmodule WeatherService do"));
    assert!(app_module.contains("def app(config \\\\ []) do"));
    assert!(app_module.contains("|> App.new()"));
    assert!(app_module.contains("|> App.run()"));
    assert!(router_module.contains("defmodule WeatherService.Router do"));
    assert!(router_module.contains("App.get(app, \"/health\", &health/1)"));

    Ok(())
}

#[test]
fn test_init_elixir_next_steps() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("elixir_steps");

    let request = InitRequest {
        project_name: "elixir_steps".to_string(),
        language: TargetLanguage::Elixir,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let response = InitEngine::execute(request)?;

    assert!(response.next_steps.len() >= 4);
    assert!(response.next_steps[0].contains("cd elixir_steps"));
    assert!(response.next_steps.iter().any(|s| s.contains("mix deps.get")));
    assert!(response.next_steps.iter().any(|s| s.contains("mix test")));
    assert!(response.next_steps.iter().any(|s| s.contains("mix run run.exs")));

    Ok(())
}

#[test]
fn test_init_php_with_uppercase_and_underscore() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("MyPhpApp");

    let request = InitRequest {
        project_name: "MyPhpApp".to_string(),
        language: TargetLanguage::Php,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let response = InitEngine::execute(request)?;

    assert!(!response.files_created.is_empty());
    assert!(project_dir.join("composer.json").exists());

    Ok(())
}

#[test]
fn test_init_invalid_python_project_name_with_hyphen() {
    let temp_dir = TempDir::new().unwrap();
    let project_dir = temp_dir.path().join("my-api");

    let request = InitRequest {
        project_name: "my-api".to_string(),
        language: TargetLanguage::Python,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let result = InitEngine::execute(request);
    assert!(result.is_err());
    assert!(!project_dir.exists());
}

#[test]
fn test_init_invalid_python_project_name_starting_with_digit() {
    let temp_dir = TempDir::new().unwrap();
    let project_dir = temp_dir.path().join("2api");

    let request = InitRequest {
        project_name: "2api".to_string(),
        language: TargetLanguage::Python,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let result = InitEngine::execute(request);
    assert!(result.is_err());
    assert!(!project_dir.exists());
}

#[test]
fn test_init_invalid_typescript_project_name_with_underscore() {
    let temp_dir = TempDir::new().unwrap();
    let project_dir = temp_dir.path().join("my_api");

    let request = InitRequest {
        project_name: "my_api".to_string(),
        language: TargetLanguage::TypeScript,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let result = InitEngine::execute(request);
    assert!(result.is_err());
    assert!(!project_dir.exists());
}

#[test]
fn test_init_invalid_rust_project_name_starting_with_digit() {
    let temp_dir = TempDir::new().unwrap();
    let project_dir = temp_dir.path().join("4rust");

    let request = InitRequest {
        project_name: "4rust".to_string(),
        language: TargetLanguage::Rust,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let result = InitEngine::execute(request);
    assert!(result.is_err());
    assert!(!project_dir.exists());
}

#[test]
fn test_init_invalid_php_project_name_starting_with_digit() {
    let temp_dir = TempDir::new().unwrap();
    let project_dir = temp_dir.path().join("5app");

    let request = InitRequest {
        project_name: "5app".to_string(),
        language: TargetLanguage::Php,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let result = InitEngine::execute(request);
    assert!(result.is_err());
    assert!(!project_dir.exists());
}

#[test]
fn test_init_empty_project_name() {
    let temp_dir = TempDir::new().unwrap();
    let project_dir = temp_dir.path().join("empty");

    let request = InitRequest {
        project_name: String::new(),
        language: TargetLanguage::Python,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let result = InitEngine::execute(request);
    assert!(result.is_err());
}

#[test]
fn test_init_in_an_existing_directory() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("existing");
    std::fs::create_dir_all(&project_dir)?;
    let request = InitRequest {
        project_name: "existing".to_string(),
        language: TargetLanguage::Python,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let response = InitEngine::execute(request.clone())?;
    assert!(response.files_created.iter().all(|file| file.is_file()));

    let manifest = project_dir.join("pyproject.toml");
    std::fs::write(&manifest, "mine")?;
    let error = InitEngine::execute(request).expect_err("the files exist");
    assert!(error.to_string().contains("already exists"), "{error}");
    assert_eq!(std::fs::read_to_string(&manifest)?, "mine");

    Ok(())
}

#[test]
fn test_init_creates_nested_directory_structure() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("nested/path/project");

    let request = InitRequest {
        project_name: "project".to_string(),
        language: TargetLanguage::Python,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let response = InitEngine::execute(request)?;

    assert!(!response.files_created.is_empty());
    assert!(project_dir.exists());
    assert!(project_dir.join("pyproject.toml").exists());

    Ok(())
}

#[test]
fn test_init_all_languages_minimal_file_count() -> anyhow::Result<()> {
    let temp_base = TempDir::new()?;

    let py_dir = temp_base.path().join("py_test");
    let py_request = InitRequest {
        project_name: "py_test".to_string(),
        language: TargetLanguage::Python,
        project_dir: py_dir,
        schema: None,
    };
    let py_response = InitEngine::execute(py_request)?;
    assert!(py_response.files_created.len() >= 6);

    let ts_dir = temp_base.path().join("ts-test");
    let ts_request = InitRequest {
        project_name: "ts-test".to_string(),
        language: TargetLanguage::TypeScript,
        project_dir: ts_dir,
        schema: None,
    };
    let ts_response = InitEngine::execute(ts_request)?;
    assert!(ts_response.files_created.len() >= 8);

    let rs_dir = temp_base.path().join("rs_test");
    let rs_request = InitRequest {
        project_name: "rs_test".to_string(),
        language: TargetLanguage::Rust,
        project_dir: rs_dir,
        schema: None,
    };
    let rs_response = InitEngine::execute(rs_request)?;
    assert!(rs_response.files_created.len() >= 6);

    let php_dir = temp_base.path().join("php_test");
    let php_request = InitRequest {
        project_name: "php_test".to_string(),
        language: TargetLanguage::Php,
        project_dir: php_dir,
        schema: None,
    };
    let php_response = InitEngine::execute(php_request)?;
    assert!(php_response.files_created.len() >= 8);

    let ex_dir = temp_base.path().join("elixir_test");
    let ex_request = InitRequest {
        project_name: "elixir_test".to_string(),
        language: TargetLanguage::Elixir,
        project_dir: ex_dir,
        schema: None,
    };
    let ex_response = InitEngine::execute(ex_request)?;
    assert!(ex_response.files_created.len() >= 7);

    Ok(())
}

#[test]
fn test_init_response_paths_are_absolute() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("absolute_test");

    let request = InitRequest {
        project_name: "absolute_test".to_string(),
        language: TargetLanguage::Python,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let response = InitEngine::execute(request)?;

    for path in &response.files_created {
        assert!(path.is_absolute(), "Path should be absolute: {:?}", path);
    }

    Ok(())
}

#[test]
fn test_init_python_single_letter_project_name() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("a");

    let request = InitRequest {
        project_name: "a".to_string(),
        language: TargetLanguage::Python,
        project_dir: project_dir.clone(),
        schema: None,
    };

    let response = InitEngine::execute(request)?;

    assert!(!response.files_created.is_empty());
    assert!(project_dir.join("src/a/__init__.py").exists());

    Ok(())
}

#[test]
fn test_init_multiple_consecutive_operations() -> anyhow::Result<()> {
    let temp_base = TempDir::new()?;

    let proj1_dir = temp_base.path().join("project1");
    let request1 = InitRequest {
        project_name: "project1".to_string(),
        language: TargetLanguage::Python,
        project_dir: proj1_dir.clone(),
        schema: None,
    };
    let response1 = InitEngine::execute(request1)?;

    let proj2_dir = temp_base.path().join("project2");
    let request2 = InitRequest {
        project_name: "project2".to_string(),
        language: TargetLanguage::TypeScript,
        project_dir: proj2_dir.clone(),
        schema: None,
    };
    let response2 = InitEngine::execute(request2)?;

    assert!(!response1.files_created.is_empty());
    assert!(!response2.files_created.is_empty());
    assert!(proj1_dir.exists());
    assert!(proj2_dir.exists());
    assert!(proj1_dir.join("pyproject.toml").exists());
    assert!(proj2_dir.join("package.json").exists());

    Ok(())
}

#[test]
fn test_init_gitignore_content() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("gitignore_test");

    let request = InitRequest {
        project_name: "gitignore_test".to_string(),
        language: TargetLanguage::Python,
        project_dir: project_dir.clone(),
        schema: None,
    };

    InitEngine::execute(request)?;

    let gitignore_path = project_dir.join(".gitignore");
    assert!(gitignore_path.exists());

    let content = std::fs::read_to_string(&gitignore_path)?;
    assert!(!content.is_empty());

    Ok(())
}

#[test]
fn test_init_readme_content() -> anyhow::Result<()> {
    let temp_dir = TempDir::new()?;
    let project_dir = temp_dir.path().join("readme_test");

    let request = InitRequest {
        project_name: "readme_test".to_string(),
        language: TargetLanguage::Python,
        project_dir: project_dir.clone(),
        schema: None,
    };

    InitEngine::execute(request)?;

    let readme_path = project_dir.join("README.md");
    assert!(readme_path.exists());

    let content = std::fs::read_to_string(&readme_path)?;
    assert!(!content.is_empty());
    assert!(content.contains('#'));

    Ok(())
}

/// Language, file of the scaffold, what it uses, and the template of the package that defines it.
type UsedName = (TargetLanguage, &'static str, &'static str, (&'static str, &'static str));

const USED_NAMES: [UsedName; 14] = [
    (
        TargetLanguage::Python,
        "src/demo/app.py",
        "@app.get(\"/health\")",
        ("pyo3/app.py.jinja", "    def get(\n"),
    ),
    (
        TargetLanguage::Python,
        "src/demo/app.py",
        "app.run()\n",
        ("pyo3/app.py.jinja", "    def run(self) -> None:"),
    ),
    (
        TargetLanguage::TypeScript,
        "src/app.ts",
        "app.get('/health', health)",
        (
            "napi/app.d.ts.jinja",
            "  get<Content = unknown>(path: string, handler: ",
        ),
    ),
    (
        TargetLanguage::TypeScript,
        "src/server.ts",
        "app.config({ host, port: 8000 });",
        ("napi/app.d.ts.jinja", "  config(config: ServerConfig): this;"),
    ),
    (
        TargetLanguage::TypeScript,
        "src/server.ts",
        "await app.run();",
        ("napi/app.d.ts.jinja", "  run(): Promise<void>;"),
    ),
    (
        TargetLanguage::Ruby,
        "lib/demo.rb",
        "Spikard::App.new(config: { port: 8000, host: HOST })",
        ("magnus/app.rb.jinja", "    def initialize(config: nil, "),
    ),
    (
        TargetLanguage::Ruby,
        "bin/server",
        "app.run\n",
        ("magnus/app.rb.jinja", "    def run\n"),
    ),
    (
        TargetLanguage::Php,
        "bin/server.php",
        "new App($config)",
        (
            "php/app.php.jinja",
            "public function __construct(private ?ServerConfig $config = null)",
        ),
    ),
    (
        TargetLanguage::Php,
        "bin/server.php",
        "use Spikard\\Php\\ServerConfig;",
        ("php/app.php.jinja", "use Spikard\\Php\\ServerConfig;"),
    ),
    (
        TargetLanguage::Php,
        "bin/server.php",
        "->get('/health', $controller->health(...))",
        (
            "php/app.php.jinja",
            "public function get(string $path, callable $handler, ",
        ),
    ),
    (
        TargetLanguage::Elixir,
        "lib/demo.ex",
        "|> App.new()",
        ("rustler/app.ex.jinja", "  def new(opts \\\\ [])"),
    ),
    (
        TargetLanguage::Elixir,
        "lib/demo.ex",
        "|> App.run()",
        ("rustler/app.ex.jinja", "  def run(%__MODULE__{} = app) do"),
    ),
    (
        TargetLanguage::Elixir,
        "lib/demo/router.ex",
        "App.get(app, \"/health\", &health/1)",
        (
            "rustler/app.ex.jinja",
            "  def {{ verb }}(app, path, handler, opts \\\\ [])",
        ),
    ),
    (
        TargetLanguage::Elixir,
        "test/demo_test.exs",
        "Spikard.App.into_router(Demo.app())",
        ("rustler/app.ex.jinja", "  def into_router(%__MODULE__{} = app) do"),
    ),
];

/// The packages take their `App` from the templates, so a scaffold calls only what a template defines.
#[test]
fn test_init_uses_names_that_the_packages_define() -> anyhow::Result<()> {
    let templates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../spikard-alef-ext/src/templates");
    let temp_dir = TempDir::new()?;

    for (index, (language, file, call, (template, definition))) in USED_NAMES.into_iter().enumerate() {
        let project_dir = temp_dir.path().join(index.to_string());
        InitEngine::execute(InitRequest {
            project_name: "demo".to_string(),
            language,
            project_dir: project_dir.clone(),
            schema: None,
        })?;

        let content = std::fs::read_to_string(project_dir.join(file))?;
        assert!(content.contains(call), "{file} does not contain {call}:\n{content}");
        let content = std::fs::read_to_string(templates.join(template))?;
        assert!(content.contains(definition), "{template} does not contain {definition}");
    }

    Ok(())
}

#[test]
fn test_init_uses_no_name_that_the_packages_lack() -> anyhow::Result<()> {
    let cases: [(TargetLanguage, &[&str]); 5] = [
        (
            TargetLanguage::Python,
            &["Spikard()", "spikard.testing", "app.run(config"],
        ),
        (TargetLanguage::TypeScript, &["new Spikard(", "HandlerFunction"]),
        (TargetLanguage::Ruby, &["class App", "class Request", "class Response"]),
        (
            TargetLanguage::Php,
            &[
                "Spikard\\Attributes",
                "Spikard\\Http",
                "Spikard\\Config",
                "registerController",
            ],
        ),
        (
            TargetLanguage::Elixir,
            &["Spikard.Router", "Spikard.start", "Spikard.Response.json"],
        ),
    ];

    for (language, missing) in cases {
        let plan = InitEngine::plan(&InitRequest {
            project_name: "demo".to_string(),
            language,
            project_dir: "/project".into(),
            schema: None,
        })?;
        assert!(!plan.files.is_empty());
        for file in plan.files {
            for name in missing {
                assert!(!file.content.contains(name), "{} contains {name}", file.path.display());
            }
        }
    }

    Ok(())
}
