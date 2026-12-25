use crate::support::{Server, TestResult};
use serde_json::json;

#[test]
fn the_factory_runs_once_per_request() -> TestResult {
    let server = Server::start(env!("CARGO_BIN_EXE_dependency-injection"), &[])?;

    for visit in 1..=2 {
        let reply = server.get("/", &[])?;
        assert_eq!(reply.status, 200);
        assert_eq!(reply.json()?, json!({ "shop": "Corner Shop", "visit": visit }));
    }
    Ok(())
}
