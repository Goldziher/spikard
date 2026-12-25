//! Tests for `spikard doctor` through the built binary.

use assert_cmd::Command;
use predicates::prelude::*;
use tempfile::tempdir;

fn spikard() -> Command {
    Command::new(assert_cmd::cargo::cargo_bin!("spikard"))
}

#[test]
fn doctor_reports_missing_tools_and_fails_when_no_check_ran() {
    let project = tempdir().expect("temp dir");
    std::fs::write(project.path().join("Cargo.toml"), "").expect("write manifest");

    spikard()
        .env("PATH", "")
        .current_dir(project.path())
        .arg("doctor")
        .assert()
        .code(6)
        .stdout(predicate::str::contains("cargo (not found)"))
        .stdout(predicate::str::contains(
            "cargo check --all-targets (not run: cargo was not found)",
        ))
        .stdout(predicate::str::contains("0 checks ran, 0 failed"))
        .stderr(predicate::str::contains("No check ran"));
}

#[test]
fn doctor_rejects_a_directory_without_a_manifest() {
    let project = tempdir().expect("temp dir");

    spikard()
        .args(["doctor", "--root"])
        .arg(project.path())
        .assert()
        .failure()
        .stderr(predicate::str::contains("No language manifest found"));
}

#[cfg(unix)]
#[test]
fn doctor_runs_the_tools_of_the_project() {
    use std::os::unix::fs::PermissionsExt;

    let project = tempdir().expect("temp dir");
    std::fs::write(project.path().join("package.json"), "{}").expect("write manifest");
    std::fs::write(project.path().join("tsconfig.json"), "{}").expect("write config");
    let bin = project.path().join("node_modules/.bin");
    std::fs::create_dir_all(&bin).expect("create bin dir");
    let tsc = bin.join("tsc");
    std::fs::write(&tsc, "#!/bin/sh\ntest \"$1\" = --noEmit\n").expect("write tool");
    std::fs::set_permissions(&tsc, std::fs::Permissions::from_mode(0o755)).expect("make tool executable");

    spikard()
        .env("PATH", "")
        .args(["doctor", "--root"])
        .arg(project.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("[passed] tsc --noEmit"))
        .stdout(predicate::str::contains("1 checks ran, 0 failed"));
}

/// The output of a check goes back to the MCP client, and the tools are code of the project.
#[cfg(unix)]
#[test]
fn doctor_hides_the_mcp_token_from_the_tools() {
    use std::os::unix::fs::PermissionsExt;

    let project = tempdir().expect("temp dir");
    std::fs::write(project.path().join("package.json"), "{}").expect("write manifest");
    std::fs::write(project.path().join("tsconfig.json"), "{}").expect("write config");
    let bin = project.path().join("node_modules/.bin");
    std::fs::create_dir_all(&bin).expect("create bin dir");
    let tsc = bin.join("tsc");
    std::fs::write(&tsc, "#!/bin/sh\necho \"token=[$SPIKARD_MCP_TOKEN]\"\nexit 1\n").expect("write tool");
    std::fs::set_permissions(&tsc, std::fs::Permissions::from_mode(0o755)).expect("make tool executable");

    spikard()
        .env("PATH", "")
        .env("SPIKARD_MCP_TOKEN", "a-token-that-must-not-be-visible")
        .args(["doctor", "--root"])
        .arg(project.path())
        .assert()
        .code(6)
        .stdout(predicate::str::contains("token=[]"))
        .stdout(predicate::str::contains("must-not-be-visible").not());
}
