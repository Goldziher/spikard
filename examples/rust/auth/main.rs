//! Per-route authentication with a JWT, a role and an API key.

// region: app
use serde_json::json;
use spikard::{ApiKeyConfig, App, AuthorizationConfig, HttpResponse, JwtConfig, RequestContext, ServerConfig, get};

fn required_env(name: &str) -> Result<String, String> {
    std::env::var(name).map_err(|_| format!("set the {name} environment variable"))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // The secret needs at least 32 bytes.
    let jwt = JwtConfig::from_secret(required_env("JWT_SECRET")?);
    let api_key = ApiKeyConfig::from_keys([required_env("API_KEY")?]).with_header_name("x-api-key");
    let admins = AuthorizationConfig {
        required_roles: vec!["admin".to_string()],
        ..AuthorizationConfig::default()
    };

    let port = std::env::var("PORT").map_or(Ok(8000), |port| port.parse::<u16>())?;
    let mut app = App::new().config(ServerConfig::builder().port(port).build()?);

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
// endregion
