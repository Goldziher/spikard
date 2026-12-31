//! The harnesses listed in `PORT_WIRING` read the port their spawner chose and pass it to the
//! server through the configuration. C# is missing because its harness runs in the test process and
//! binds port 0. These tests check the generated text, not that a binding applies the configuration it
//! receives. ~keep

use std::path::PathBuf;

use alef::{E2eConfig, Extension, FixtureGroup, ResolvedCrateConfig, group_fixtures, load_fixtures};
use spikard_e2e_http::E2eHttpExtension;

const HARNESS_PORT: u16 = 8123;

/// The harness file of each language, how it reads the port, and how the port reaches the server.
const PORT_WIRING: [(&str, &str, &str, &str); 10] = [
    (
        "python",
        "app_harness.py",
        r#"_port = int(os.environ.get("SPIKARD_SERVER_PORT", "8123"))"#,
        r#"app = App(ServerConfig(host="127.0.0.1", port=_port))"#,
    ),
    (
        "ruby",
        "app_harness.rb",
        r#"port = Integer(ENV.fetch("SPIKARD_SERVER_PORT", "8123"))"#,
        r#"APP.config(Spikard::ServerConfig.new(host: "127.0.0.1", port: port))"#,
    ),
    (
        "node",
        "app_harness.mjs",
        "const _port = process.env.SPIKARD_SERVER_PORT ? Number(process.env.SPIKARD_SERVER_PORT) : 8123;",
        "config.port = _port;\napp.config(config);",
    ),
    (
        "php",
        "app_harness.php",
        "$_port = $_envPort !== false ? (int)$_envPort : 8123;",
        "$_config->port = $_port;\n$app = $app->config($_config);",
    ),
    (
        "elixir",
        "app_harness.exs",
        r#"System.get_env("SPIKARD_SERVER_PORT", "8123") |> String.to_integer()"#,
        "port: effective_port\n})\n\napp = Spikard.App.config(app, config)",
    ),
    (
        "dart",
        "app_harness.dart",
        "final port = int.tryParse(Platform.environment['SPIKARD_SERVER_PORT'] ?? '') ?? 8123;",
        "app.config(\n    config: await createServerConfigFromJson(\n      json: jsonEncode({'host': host, 'port': port}),",
    ),
    (
        "swift",
        "main.swift",
        r#"let effectivePort = ProcessInfo.processInfo.environment["SPIKARD_SERVER_PORT"].flatMap { UInt16($0) } ?? 8123"#,
        r#"try app.config(host: "127.0.0.1", port: effectivePort)"#,
    ),
    // The Go harness has its own fixed default port. ~keep
    (
        "go",
        "main.go",
        r#"os.Getenv("SPIKARD_SERVER_PORT")"#,
        "ServerConfig{Host: &listenHost, Port: &port}",
    ),
    (
        "java",
        "HarnessMain.java",
        r#"System.getenv("SPIKARD_SERVER_PORT")"#,
        "app.config(ServerConfig.builder().withHost(effectiveHost).withPort(effectivePort).build());",
    ),
    (
        "kotlin",
        "HarnessMain.kt",
        r#"System.getenv("SPIKARD_SERVER_PORT")"#,
        "app.config(ServerConfig.builder().withHost(HOST).withPort(port).build())",
    ),
];

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn groups() -> Vec<FixtureGroup> {
    group_fixtures(&load_fixtures(&fixtures_dir()).expect("fixtures load"))
}

fn e2e_config() -> E2eConfig {
    let mut config = E2eConfig {
        fixtures: fixtures_dir().display().to_string(),
        ..E2eConfig::default()
    };
    config.harness.imports = vec!["spikard".to_owned()];
    config.harness.port = HARNESS_PORT;
    config
}

/// The crate configuration with the `App.config` exclusion that alef.toml declares, because a
/// renderer that honours it would drop the call that passes the port. ~keep
fn crate_config() -> ResolvedCrateConfig {
    let mut config = ResolvedCrateConfig::default();
    config.exclude.methods = vec!["App.config".to_owned()];
    config
}

/// The text of the one generated file with this name.
fn harness(language: &str, file_name: &str) -> String {
    let files = E2eHttpExtension::new()
        .emit_e2e(&groups(), &e2e_config(), &crate_config(), language, &[], &[])
        .expect("harness renders");
    let mut matching = files.into_iter().filter(|file| file.path.ends_with(file_name));
    let file = matching
        .next()
        .unwrap_or_else(|| panic!("{language} emits {file_name}"));
    assert!(matching.next().is_none(), "{language} emits {file_name} twice");
    file.content
}

#[test]
fn harness_passes_the_allocated_port_through_the_configuration() {
    for (language, file_name, read, configure) in PORT_WIRING {
        let content = harness(language, file_name);
        let read_at = content
            .find(read)
            .unwrap_or_else(|| panic!("{language} does not read the port with `{read}`"));
        let configured_at = content
            .find(configure)
            .unwrap_or_else(|| panic!("{language} does not configure the port with `{configure}`"));
        assert!(
            read_at < configured_at,
            "{language} configures the server before it reads the port"
        );
    }
}

#[test]
fn python_harness_runs_the_app_that_holds_the_configuration() {
    let content = harness("python", "app_harness.py");
    assert!(content.contains("\nfrom spikard import (\n"));
    assert!(content.contains("\n    ServerConfig,\n"));
    assert_eq!(content.lines().last(), Some("app.run()"));
}

#[test]
fn java_harness_falls_back_to_the_configured_port() {
    let content = harness("java", "HarnessMain.java");
    assert!(content.contains("effectivePort = 8123;"));
    assert!(!content.contains("8000"));
}
