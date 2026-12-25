//! A generated project refuses a request without the credentials its specification asks for.
//!
//! The Rust project runs here. The tests of the Python, Ruby and Node packages do the same with the
//! projects in `crates/spikard-codegen/tests/fixtures/security_projects`.

#[path = "support/quality.rs"]
mod quality;

use quality::QualityValidator;
use spikard_cli::codegen::{
    CodegenEngine, CodegenRequest, CodegenTargetKind, DtoConfig, SchemaKind, TargetLanguage, generate_from_openapi,
};
use std::path::{Path, PathBuf};
use tempfile::tempdir;

/// The tokens are signed with `SECRET` and expire in 2100. The second one has the role `admin`.
const RUST: &str = r##"
pub mod api;

#[cfg(test)]
mod tests {
    use crate::api::handlers::{self, ApiHandlers};
    use crate::api::{Credentials, Handlers, Security, build_app};
    use axum::body::Body;
    use axum::http::{Response, StatusCode};
    use spikard::testing::test_client_from_app;
    use spikard::{HandlerResult, JwtAuthConfig, RequestContext, TestClient};

    const SECRET: &str = "a-test-secret-of-at-least-32-bytes";
    const TOKEN: &str = "Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJ0ZXN0ZXIiLCJleHAiOjQxMDI0NDQ4MDAsInJvbGVzIjpbXX0.BXug4xJetPYA4PNQNsl_2dTGyEBYdJ5Gr20k-LpHiBg";
    const ADMIN: &str = "Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJ0ZXN0ZXIiLCJleHAiOjQxMDI0NDQ4MDAsInJvbGVzIjpbImFkbWluIl19.sDHHIKMT7fBp2WBxnedJq0CIO8DOWgO4Hy_hKQ6kFvc";

    fn ok() -> HandlerResult {
        Ok(Response::builder()
            .header("content-type", "application/json")
            .body(Body::from(r#"{"ok":true}"#))
            .expect("a response"))
    }

    struct Answers;

    impl Handlers for Answers {
        async fn health(&self, _: RequestContext) -> HandlerResult {
            ok()
        }
        async fn me(&self, _: RequestContext) -> HandlerResult {
            ok()
        }
        async fn admin(&self, _: RequestContext) -> HandlerResult {
            ok()
        }
        async fn reports(&self, _: RequestContext) -> HandlerResult {
            ok()
        }
        async fn replace_report(&self, _: RequestContext) -> HandlerResult {
            ok()
        }
        async fn feed(&self, _: RequestContext) -> HandlerResult {
            ok()
        }
        async fn either(&self, _: RequestContext) -> HandlerResult {
            ok()
        }
        async fn with_oauth(&self, _: RequestContext) -> HandlerResult {
            ok()
        }
        async fn with_oidc(&self, _: RequestContext) -> HandlerResult {
            ok()
        }
        async fn with_mtls(&self, _: RequestContext) -> HandlerResult {
            ok()
        }
        async fn with_basic(&self, _: RequestContext) -> HandlerResult {
            ok()
        }
        async fn authorize_oauth(&self, _: Credentials, _: &[&str]) -> StatusCode {
            StatusCode::UNAUTHORIZED
        }
        async fn authorize_oidc(&self, credentials: Credentials, scopes: &[&str]) -> StatusCode {
            match credentials.headers.get("authorization") {
                Some(_) if scopes == ["profile"] => StatusCode::OK,
                _ => StatusCode::UNAUTHORIZED,
            }
        }
        async fn authorize_partner_key(&self, credentials: Credentials, _: &[&str]) -> StatusCode {
            match credentials.query.get("partner_key") {
                Some(keys) if keys == &["good"] => StatusCode::OK,
                Some(_) => StatusCode::FORBIDDEN,
                None => StatusCode::UNAUTHORIZED,
            }
        }
        async fn authorize_client_certificate(&self, _: Credentials, _: &[&str]) -> StatusCode {
            StatusCode::INTERNAL_SERVER_ERROR
        }
        async fn authorize_basic_auth(&self, _: Credentials, _: &[&str]) -> StatusCode {
            StatusCode::OK
        }
    }

    fn client(handlers: impl Handlers) -> TestClient {
        let security = Security {
            bearer_auth: JwtAuthConfig {
                enabled: true,
                secret: Some(SECRET.to_owned()),
                public_key: None,
                algorithm: "HS256".to_owned(),
                audience: None,
                issuer: None,
                leeway: 0,
            },
            api_key: vec!["report-key".to_owned()],
        };
        test_client_from_app(build_app(handlers, &security).expect("the application")).expect("a client")
    }

    async fn get(client: &TestClient, path: &str, headers: &[(&str, &str)]) -> u16 {
        let headers = headers
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        client.get(path, None, Some(headers)).await.expect("a response").status
    }

    #[tokio::test]
    async fn an_operation_needs_its_credentials() {
        let client = client(Answers);
        let key = ("X-Reports-Key", "report-key");
        for (path, headers, status) in [
            ("/health", vec![], 200),
            ("/feed", vec![], 200),
            ("/me", vec![], 401),
            ("/me", vec![("Authorization", "Bearer a.b.c")], 401),
            ("/me", vec![key], 401),
            ("/me", vec![("Authorization", TOKEN)], 200),
            ("/admin", vec![], 401),
            ("/admin", vec![("Authorization", TOKEN)], 403),
            ("/admin", vec![("Authorization", ADMIN)], 200),
            ("/reports", vec![], 401),
            ("/reports", vec![("X-Reports-Key", "another")], 401),
            ("/reports", vec![("Authorization", TOKEN)], 401),
            ("/reports", vec![key], 200),
            ("/either", vec![], 401),
            ("/either", vec![key], 200),
        ] {
            assert_eq!(get(&client, path, &headers).await, status, "{path} {headers:?}");
        }
    }

    #[tokio::test]
    async fn two_schemes_are_needed_together() {
        let client = client(Answers);
        for (headers, status) in [
            (vec![("Authorization", TOKEN)], 401),
            (vec![("X-Reports-Key", "report-key")], 401),
            (vec![("Authorization", TOKEN), ("X-Reports-Key", "report-key")], 200),
        ] {
            let names = headers
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect();
            let body = serde_json::json!({ "ok": true });
            let response = client.put("/reports/7", Some(body), None, Some(names)).await.expect("a response");
            assert_eq!(response.status, status, "{headers:?}");
        }
    }

    #[tokio::test]
    async fn a_hook_decides_about_the_other_schemes() {
        let client = client(Answers);
        let token = [("Authorization", "Bearer opaque")];
        for (path, headers, status) in [
            ("/oidc?partner_key=good", &[][..], 401),
            ("/oidc", &token[..], 401),
            ("/oidc?partner_key=bad", &token[..], 403),
            ("/oidc?partner_key=good", &token[..], 200),
            // Neither 200 nor 403.
            ("/mtls", &[][..], 401),
            ("/basic", &[][..], 200),
        ] {
            assert_eq!(get(&client, path, headers).await, status, "{path}");
        }
        let refused = client.get("/mtls", None, None).await.expect("a response");
        assert_eq!(refused.headers["content-type"], "application/problem+json");
        assert_eq!(refused.json().expect("JSON")["status"], 401);
    }

    #[tokio::test]
    async fn a_hook_that_is_not_written_refuses() {
        let client = client(ApiHandlers);
        for path in ["/oidc", "/mtls", "/basic"] {
            assert_eq!(get(&client, path, &[("Authorization", TOKEN)]).await, 401, "{path}");
        }
    }

    #[test]
    fn a_missing_secret_is_an_error() {
        let error = handlers::security().err().expect("the variables are not set");
        assert!(error.to_string().contains("BEARER_AUTH_JWT_SECRET"), "{error}");
    }
}
"##;

fn schema() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/openapi_schemas/security_3_1.yaml")
}

fn write_project(language: TargetLanguage, output: &Path) {
    CodegenEngine::execute(CodegenRequest {
        schema_path: schema(),
        schema_kind: SchemaKind::OpenApi,
        target: CodegenTargetKind::Server {
            language,
            output: Some(output.to_path_buf()),
        },
        dto: None,
    })
    .expect("generation should succeed");
}

#[test]
fn a_rust_project_checks_credentials() {
    let dir = tempdir().expect("temp dir");
    let output = dir.path().join("api");
    write_project(TargetLanguage::Rust, &output);
    QualityValidator::new(TargetLanguage::Rust)
        .run_rust_project_tests(&output, RUST)
        .unwrap_or_else(|error| panic!("{error}"));
}

#[test]
fn a_secured_rust_project_fits_together() {
    assert_fits_together(TargetLanguage::Rust);
}

#[test]
fn a_secured_python_project_fits_together() {
    assert_fits_together(TargetLanguage::Python);
}

#[test]
fn a_secured_typescript_project_fits_together() {
    assert_fits_together(TargetLanguage::TypeScript);
}

fn assert_fits_together(language: TargetLanguage) {
    let dir = tempdir().expect("temp dir");
    let output = dir.path().join("api");
    write_project(language, &output);
    QualityValidator::new(language)
        .check_project(&output)
        .unwrap_or_else(|error| panic!("{language:?}: {error}"));
}

/// The preview back ends write no authentication.
#[test]
fn preview_back_ends_report_every_secured_operation() {
    for language in [TargetLanguage::Php, TargetLanguage::Elixir] {
        let generated =
            generate_from_openapi(&schema(), language, &DtoConfig::default()).expect("generation should succeed");
        let reported: Vec<(&str, &str)> = generated
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.message.contains("does not check credentials"))
            .map(|diagnostic| (diagnostic.pointer.as_str(), diagnostic.message.as_str()))
            .collect();
        assert_eq!(
            reported.len(),
            10,
            "{language:?}: every operation but `health`: {reported:?}"
        );
        assert!(
            reported.contains(&(
                "/paths/~1me/get",
                "the generated code does not check credentials: `bearerAuth`"
            )),
            "{language:?}: {reported:?}"
        );
    }
}
