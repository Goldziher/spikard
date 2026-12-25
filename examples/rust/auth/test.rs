use crate::support::{Server, TestResult, throwaway_secret};
use jsonwebtoken::{EncodingKey, Header, encode};
use serde_json::json;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const BINARY: &str = env!("CARGO_BIN_EXE_auth");

struct Fixture {
    server: Server,
    jwt_secret: String,
    api_key: String,
}

fn start() -> TestResult<Fixture> {
    let jwt_secret = throwaway_secret()?;
    let api_key = throwaway_secret()?;
    let server = Server::start(BINARY, &[("JWT_SECRET", &jwt_secret), ("API_KEY", &api_key)])?;
    Ok(Fixture {
        server,
        jwt_secret,
        api_key,
    })
}

fn bearer(secret: &str, roles: &[&str]) -> TestResult<String> {
    let expires = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() + 60;
    let claims = json!({ "sub": "ada", "exp": expires, "roles": roles });
    let token = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes())?,
    )?;
    Ok(format!("Bearer {token}"))
}

#[test]
fn a_valid_token_reaches_the_handler() -> TestResult {
    let fixture = start()?;
    let token = bearer(&fixture.jwt_secret, &[])?;
    let reply = fixture.server.get("/account", &[("authorization", &token)])?;

    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()?, json!({ "plan": "free" }));
    Ok(())
}

#[test]
fn a_missing_or_forged_token_is_unauthorized() -> TestResult {
    let fixture = start()?;

    let missing = fixture.server.get("/account", &[])?;
    assert_eq!(missing.status, 401);
    assert_eq!(missing.json()?["title"], "Missing or invalid Authorization header");

    let forged = bearer(&format!("not-{}", fixture.jwt_secret), &["admin"])?;
    let reply = fixture.server.get("/account", &[("authorization", &forged)])?;
    assert_eq!(reply.status, 401);
    assert_eq!(reply.json()?["title"], "JWT validation failed");
    Ok(())
}

#[test]
fn the_admin_route_needs_the_admin_role() -> TestResult {
    let fixture = start()?;

    let member = bearer(&fixture.jwt_secret, &["member"])?;
    let denied = fixture.server.get("/admin", &[("authorization", &member)])?;
    assert_eq!(denied.status, 403);
    assert_eq!(denied.json()?["title"], "Insufficient permissions");

    let admin = bearer(&fixture.jwt_secret, &["admin"])?;
    let allowed = fixture.server.get("/admin", &[("authorization", &admin)])?;
    assert_eq!(allowed.status, 200);
    assert_eq!(allowed.json()?, json!({ "users": 3 }));
    Ok(())
}

#[test]
fn the_report_route_needs_the_api_key() -> TestResult {
    let fixture = start()?;

    let missing = fixture.server.get("/report", &[])?;
    assert_eq!(missing.status, 401);
    assert_eq!(missing.json()?["title"], "Missing API key");

    let wrong = fixture.server.get("/report", &[("x-api-key", "wrong")])?;
    assert_eq!(wrong.status, 401);
    assert_eq!(wrong.json()?["title"], "Invalid API key");

    let reply = fixture.server.get("/report", &[("x-api-key", &fixture.api_key)])?;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()?, json!({ "orders": 12 }));
    Ok(())
}

#[test]
fn the_app_does_not_start_without_a_secret() -> TestResult {
    let output = Command::new(BINARY)
        .env_remove("JWT_SECRET")
        .env_remove("API_KEY")
        .output()?;

    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr)?;
    assert!(stderr.contains("JWT_SECRET"), "unexpected output: {stderr}");
    Ok(())
}
