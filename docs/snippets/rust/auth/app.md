```rust
use serde_json::json;
use spikard::{ApiKeyAuthConfig, App, AuthorizationConfig, HttpResponse, JwtAuthConfig, RequestContext, get};

fn required_env(name: &str) -> Result<String, String> {
    std::env::var(name).map_err(|_| format!("set the {name} environment variable"))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let jwt = JwtAuthConfig {
        enabled: true,
        secret: Some(required_env("JWT_SECRET")?),
        public_key: None,
        algorithm: "HS256".to_string(),
        audience: None,
        issuer: None,
        leeway: 0,
    };
    let api_key = ApiKeyAuthConfig {
        enabled: true,
        keys: vec![required_env("API_KEY")?],
        header_name: "x-api-key".to_string(),
    };
    let admins = AuthorizationConfig {
        required_roles: vec!["admin".to_string()],
        ..AuthorizationConfig::default()
    };

    let mut app = App::new();

    app.route(get("/account").jwt_auth(jwt.clone()), |_ctx: RequestContext| async {
        Ok(HttpResponse::json(json!({ "plan": "free" })))
    })?;

    app.route(
        get("/admin").jwt_auth(jwt).authorization(admins),
        |_ctx: RequestContext| async { Ok(HttpResponse::json(json!({ "users": 3 }))) },
    )?;

    app.route(get("/report").api_key_auth(api_key), |_ctx: RequestContext| async {
        Ok(HttpResponse::json(json!({ "orders": 12 })))
    })?;

    app.run().await?;
    Ok(())
}
```
