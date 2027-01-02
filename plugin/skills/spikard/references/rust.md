<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:20ebdd2db857254cda7e9327929fda7b9f3bcef036896e69748cb8858389b1d3
Source-Hash: blake3:9afbdc9f1b447db8b7229614057b2fadaff12957483e0e697c89e93fe10c3055
Schema-Version: v1
-->

# Rust

```bash
cargo add spikard
cargo add axum schemars serde_json
cargo add serde --features derive
cargo add tokio --features full
```

`StatusCode` comes from `axum`. Take the version of `axum` that `spikard` uses, because the types of two major versions do not match. The server listens on `http://127.0.0.1:8000`.

## Handler

<!-- example: rust/hello-world/app -->

```rust
use serde_json::json;
use spikard::{App, HttpResponse, RequestContext, ServerConfig, get};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("PORT").map_or(Ok(8000), |port| port.parse::<u16>())?;
    let mut app = App::new().config(ServerConfig::builder().port(port).build()?);

    app.route(get("/hello/{name}"), |ctx: RequestContext| async move {
        let name = ctx.path_param("name").unwrap_or("World");
        Ok(HttpResponse::json(json!({ "message": format!("Hello, {name}!") })))
    })?;

    app.run().await?;
    Ok(())
}
```

- `get`, `post`, `put`, `patch` and `delete` build a route. `App::route` returns an error for an invalid route, so propagate it.
- `ctx.path_param("name")` returns a segment of the path, `ctx.json::<T>()` the body.

## Validation

<!-- example: rust/validation/app -->

```rust
use axum::http::StatusCode;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use spikard::{App, HandlerError, HttpResponse, RequestContext, ServerConfig, post};

#[derive(Deserialize, JsonSchema, Serialize)]
struct Order {
    #[schemars(length(min = 2))]
    item: String,
    #[schemars(range(min = 1, max = 100))]
    quantity: u32,
}

spikard::impl_schema!(Order);

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("PORT").map_or(Ok(8000), |port| port.parse::<u16>())?;
    let mut app = App::new().config(ServerConfig::builder().port(port).build()?);

    app.route(
        post("/orders").request_body::<Order>(),
        |ctx: RequestContext| async move {
            let order: Order = ctx.json()?;
            let response = HttpResponse::json_from(&order).map_err(HandlerError::internal)?;
            Ok(response.with_status(StatusCode::CREATED))
        },
    )?;

    app.run().await?;
    Ok(())
}
```

`request_body::<T>()` takes the schema from `spikard::Schema`, which `impl_schema!` implements for a type that derives `JsonSchema`. Without it, the core does not check the body.

## Authentication

<!-- example: rust/auth/app -->

```rust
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
```

## Configuration

`ServerConfig::builder()` ends with `build()`, which returns an error when a dependency cannot be registered. Pass the result to `App::new().config(config)`.

## Errors

<!-- example: rust/error-handling/app -->

```rust
use axum::http::StatusCode;
use serde_json::json;
use spikard::{App, HandlerError, HttpResponse, ProblemDetails, RequestContext, ServerConfig, delete, get};

struct Order {
    id: &'static str,
    status: &'static str,
}

const ORDERS: [Order; 2] = [
    Order {
        id: "1",
        status: "open",
    },
    Order {
        id: "2",
        status: "shipped",
    },
];

fn find_order(ctx: &RequestContext) -> Option<&'static Order> {
    let id = ctx.path_param("id")?;
    ORDERS.iter().find(|order| order.id == id)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("PORT").map_or(Ok(8000), |port| port.parse::<u16>())?;
    let mut app = App::new().config(ServerConfig::builder().port(port).build()?);

    app.route(get("/orders/{id}"), |ctx: RequestContext| async move {
        let Some(order) = find_order(&ctx) else {
            return Err(HandlerError::from(ProblemDetails::not_found("There is no such order")));
        };
        Ok(HttpResponse::json(json!({ "status": order.status })))
    })?;

    app.route(delete("/orders/{id}"), |ctx: RequestContext| async move {
        let Some(order) = find_order(&ctx) else {
            return Err(HandlerError::from(ProblemDetails::not_found("There is no such order")));
        };
        if order.status == "shipped" {
            let problem = ProblemDetails::new(
                "https://example.com/problems/order-shipped",
                "Order Already Shipped",
                StatusCode::CONFLICT,
            )
            .with_detail("A shipped order cannot be cancelled")
            .with_extension("code", json!("order_shipped"))
            .with_extension("order_id", json!(order.id));
            return Err(HandlerError::from(problem));
        }
        Ok(HttpResponse::json(json!({ "status": "cancelled" })))
    })?;

    app.run().await?;
    Ok(())
}
```

## Tests

Build the application in a function, so that `main` and the tests use the same routes:

<!-- example: rust/testing/app -->

```rust
use serde_json::{Value, json};
use spikard::{App, AppError, HttpResponse, RequestContext, post};

/// Build the application, so that `main` serves the same routes the tests call.
pub fn build_app() -> Result<App, AppError> {
    let mut app = App::new();

    app.route(
        post("/sum").request_schema_json(json!({
            "type": "object",
            "properties": { "numbers": { "type": "array", "items": { "type": "integer" } } },
            "required": ["numbers"],
        })),
        |ctx: RequestContext| async move {
            let numbers = ctx.body_value()?["numbers"].as_array().cloned().unwrap_or_default();
            let sum: i64 = numbers.iter().filter_map(Value::as_i64).sum();
            Ok(HttpResponse::json(json!({ "sum": sum })))
        },
    )?;

    Ok(app)
}
```

`TestServer` calls it in process, with validation and middleware:

<!-- example: rust/testing/in-process -->

```rust
use app::build_app;
use serde_json::json;
use spikard::testing::TestServer;
use spikard::{Body, Request};

#[tokio::test]
async fn adds_the_numbers_in_process() -> TestResult {
    let server = TestServer::from_app(build_app()?)?;
    let request = Request::post("/sum")
        .header("content-type", "application/json")
        .body(Body::from(json!({ "numbers": [1, 2, 3] }).to_string()))?;

    let response = server.call(request).await?;

    assert_eq!(response.status, 200);
    assert_eq!(response.json()?, json!({ "sum": 6 }));
    Ok(())
}
```

`TestResult` is `Result<(), Box<dyn std::error::Error>>`.
