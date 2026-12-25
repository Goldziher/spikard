<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:4aa1f3dd755668149ded9a037581fcf117d12228bfe4df842c03a41a524a9511
Source-Hash: blake3:f93524fe6066b58d79ee97f45b8cb78d511e6f1f2e867b000f6a43620c5da20d
Schema-Version: v1
-->

# Rust

```bash
cargo add spikard axum schemars serde_json
cargo add serde --features derive
cargo add tokio --features full
```

`StatusCode` and the response types come from `axum`. Take the versions of `axum` and `schemars` that `spikard` uses, because the types of two major versions do not match. The server listens on `http://127.0.0.1:8000`.

## Handler

<!-- example: rust/hello-world/app -->

```rust
use axum::response::{IntoResponse, Json};
use serde_json::json;
use spikard::{App, RequestContext, get};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();

    app.route(get("/hello/{name}"), |ctx: RequestContext| async move {
        let name = ctx.path_param("name").unwrap_or("World");
        Ok(Json(json!({ "message": format!("Hello, {name}!") })).into_response())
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
use axum::response::{IntoResponse, Json};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use spikard::{App, RequestContext, post};

#[derive(Deserialize, JsonSchema, Serialize)]
struct Order {
    #[schemars(length(min = 2))]
    item: String,
    #[schemars(range(min = 1, max = 100))]
    quantity: u32,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();

    app.route(
        post("/orders").request_body::<Order>(),
        |ctx: RequestContext| async move {
            let order: Order = ctx.json()?;
            Ok((StatusCode::CREATED, Json(order)).into_response())
        },
    )?;

    app.run().await?;
    Ok(())
}
```

`request_body::<T>()` takes the schema from `JsonSchema`. Without it, the core does not check the body.

## Authentication

<!-- example: rust/auth/app -->

```rust
use axum::response::{IntoResponse, Json};
use serde_json::json;
use spikard::{ApiKeyAuthConfig, App, AuthorizationConfig, JwtAuthConfig, RequestContext, get};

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
        Ok(Json(json!({ "plan": "free" })).into_response())
    })?;

    app.route(
        get("/admin").jwt_auth(jwt).authorization(admins),
        |_ctx: RequestContext| async { Ok(Json(json!({ "users": 3 })).into_response()) },
    )?;

    app.route(get("/report").api_key_auth(api_key), |_ctx: RequestContext| async {
        Ok(Json(json!({ "orders": 12 })).into_response())
    })?;

    app.run().await?;
    Ok(())
}
```

## Configuration

`ServerConfig::builder()` ends with `build()`, which returns an error for an invalid value. Pass the result to `App::new().config(config)`.

## Errors

<!-- example: rust/error-handling/app -->

```rust
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Json, Response};
use serde_json::json;
use spikard::{App, ProblemDetails, RequestContext, delete, get};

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

fn problem_response(problem: &ProblemDetails) -> Response {
    let headers = [(header::CONTENT_TYPE, "application/problem+json")];
    (problem.status_code(), headers, Json(problem)).into_response()
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();

    app.route(get("/orders/{id}"), |ctx: RequestContext| async move {
        let Some(order) = find_order(&ctx) else {
            return Ok(problem_response(&ProblemDetails::not_found("There is no such order")));
        };
        Ok(Json(json!({ "status": order.status })).into_response())
    })?;

    app.route(delete("/orders/{id}"), |ctx: RequestContext| async move {
        let Some(order) = find_order(&ctx) else {
            return Ok(problem_response(&ProblemDetails::not_found("There is no such order")));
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
            return Ok(problem_response(&problem));
        }
        Ok(Json(json!({ "status": "cancelled" })).into_response())
    })?;

    app.run().await?;
    Ok(())
}
```

## Tests

Build the application in a function, so that `main` and the tests use the same routes:

<!-- example: rust/testing/app -->

```rust
use axum::response::{IntoResponse, Json};
use serde_json::{Value, json};
use spikard::{App, AppError, RequestContext, post};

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
            let numbers = ctx.body_value()["numbers"].as_array().cloned().unwrap_or_default();
            let sum: i64 = numbers.iter().filter_map(Value::as_i64).sum();
            Ok(Json(json!({ "sum": sum })).into_response())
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
