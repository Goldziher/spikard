#[test]
fn spikard_help_succeeds() {
    let exe = env!("CARGO_BIN_EXE_spikard");
    let output = std::process::Command::new(exe)
        .arg("--help")
        .output()
        .expect("run failed");

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("spikard"));
}

#[test]
fn spikard_generate_help_succeeds() {
    let exe = env!("CARGO_BIN_EXE_spikard");
    let output = std::process::Command::new(exe)
        .args(["generate", "--help"])
        .output()
        .expect("run failed");

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("generate"));
}

fn generate_help(target: &[&str]) -> String {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_spikard"))
        .arg("generate")
        .args(target)
        .arg("--help")
        .output()
        .expect("run failed");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn generate_sql_help_says_preview_and_names_the_files() {
    let help = generate_help(&["sql"]);
    assert!(help.starts_with("Preview: "), "{help}");
    assert!(help.contains("without handlers"), "{help}");
    for file in ["handlers.json", "openapi.json", "spikard-sql.json"] {
        assert!(help.contains(file), "{file} is not in the help:\n{help}");
    }
}

#[test]
fn generate_help_lists_sql_as_a_preview() {
    let help = generate_help(&[]);
    let sql = help
        .lines()
        .find(|line| line.trim_start().starts_with("sql "))
        .expect("the help lists sql");
    assert!(sql.contains("Preview: "), "{sql}");
}

#[test]
fn generate_help_labels_the_previews() {
    for (target, label) in [
        ("openapi", "PHP and Elixir are previews"),
        ("jsonrpc", "PHP and Elixir are previews"),
        ("graphql", "(preview, outside the stability policy)"),
        ("protobuf", "(preview, outside the stability policy)"),
    ] {
        let help = generate_help(&[target]);
        let words = help.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(words.contains(label), "{target} does not say {label:?}:\n{help}");
    }
}
