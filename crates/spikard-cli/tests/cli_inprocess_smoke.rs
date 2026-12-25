#[path = "support/schemas.rs"]
mod schemas;

use schemas::copy_schema;
use spikard_cli::cli::run_from;

#[test]
fn cli_can_generate_jsonrpc_in_process() {
    let dir = tempfile::tempdir().expect("tempdir");
    let schema = copy_schema(dir.path(), "user-api.openrpc.json");
    let output_path = dir.path().join("rpc");

    run_from([
        "spikard".to_string(),
        "generate".to_string(),
        "jsonrpc".to_string(),
        schema.display().to_string(),
        "--lang".to_string(),
        "python".to_string(),
        "--output".to_string(),
        output_path.display().to_string(),
        "--root".to_string(),
        dir.path().display().to_string(),
    ])
    .expect("cli run");

    assert!(output_path.join("handlers.py").exists());
}

#[test]
fn cli_can_generate_php_dtos_in_process() {
    let dir = tempfile::tempdir().expect("tempdir");

    run_from([
        "spikard".to_string(),
        "generate".to_string(),
        "php-dto".to_string(),
        "--output".to_string(),
        dir.path().display().to_string(),
        "--root".to_string(),
        dir.path().display().to_string(),
    ])
    .expect("cli run");

    let entries = std::fs::read_dir(dir.path()).expect("read dir").count();
    assert!(entries > 0);
}
