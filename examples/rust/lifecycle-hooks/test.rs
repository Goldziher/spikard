use crate::support::{Server, TestResult};
use serde_json::json;

fn start() -> TestResult<Server> {
    Server::start(env!("CARGO_BIN_EXE_lifecycle-hooks"), &[])
}

#[test]
fn the_response_hook_adds_a_header() -> TestResult {
    let reply = start()?.get("/projects", &[("x-tenant", "acme")])?;

    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()?, json!({ "projects": ["apollo"] }));
    assert_eq!(reply.header("x-region"), Some("eu-north"));
    Ok(())
}

#[test]
fn the_request_hook_answers_before_the_handler() -> TestResult {
    let reply = start()?.get("/projects", &[])?;

    assert_eq!(reply.status, 400);
    assert_eq!(reply.json()?["detail"], "The x-tenant header is required");
    Ok(())
}

#[test]
fn the_hooks_run_on_every_route() -> TestResult {
    let server = start()?;

    assert_eq!(server.get("/health", &[])?.status, 400);

    let reply = server.get("/health", &[("x-tenant", "acme")])?;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()?, json!({ "status": "ok" }));
    assert_eq!(reply.header("x-region"), Some("eu-north"));
    Ok(())
}
