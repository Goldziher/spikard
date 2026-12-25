//! `App::route` refuses a route whose tool metadata cannot be used, and says which route and which field. Building the
//! router refuses two routes with the same tool name.

use axum::http::StatusCode;
use serde_json::json;
use spikard::testing::test_client_from_app;
use spikard::{
    ApiKeyConfig, App, AppError, HttpResponse, Method, RequestContext, Route, RouteBuilder, ServerConfig, ToolInfo,
    get, post, put,
};
use spikard_core::RouteTool;

/// Register `route` in a new application and return the text of the refusal.
fn register(route: RouteBuilder) -> Result<(), String> {
    let mut app = App::new();
    match app.route(route, |_ctx: RequestContext| async {
        Ok(HttpResponse::new(StatusCode::OK))
    }) {
        Ok(_) => Ok(()),
        Err(AppError::Route(message)) => Err(message),
        Err(error) => panic!("not a registration error: {error}"),
    }
}

/// An application with one route for each builder.
fn app(config: ServerConfig, routes: impl IntoIterator<Item = RouteBuilder>) -> App {
    let mut app = App::new().config(config);
    for route in routes {
        app.route(route, |_ctx: RequestContext| async {
            Ok(HttpResponse::new(StatusCode::OK))
        })
        .expect("each route is valid on its own");
    }
    app
}

fn refusal(message: &str) -> Result<(), String> {
    Err(message.to_string())
}

#[test]
fn an_invalid_field_is_an_error_with_the_field_and_the_route() {
    for (tool, message) in [
        (
            ToolInfo::new("list users", "List the users."),
            "tool `name` of GET /users: \"list users\" has a character other than an ASCII letter, a digit, `_`, `.` \
             or `-`",
        ),
        (
            ToolInfo::new("", "List the users."),
            "tool `name` of GET /users: it has 0 characters, not 1 to 128",
        ),
        (
            ToolInfo::new("x".repeat(129), "List the users."),
            "tool `name` of GET /users: it has 129 characters, not 1 to 128",
        ),
        (
            ToolInfo::new("list_users", ""),
            "tool `description` of GET /users: it is empty",
        ),
        (
            ToolInfo::new("list_users", "List the users.").title(" "),
            "tool `title` of GET /users: it is empty",
        ),
    ] {
        assert_eq!(register(get("/users").tool(tool)), refusal(message));
    }
}

#[test]
fn a_name_of_128_characters_is_valid() {
    let tool = ToolInfo::new("x".repeat(128), "List the users.");
    assert_eq!(register(get("/users").tool(tool)), Ok(()));
}

#[test]
fn a_route_with_uploaded_files_is_refused_only_as_a_tool() {
    let route = || post("/avatars").file_params_json(json!({ "avatar": { "required": true } }));
    assert_eq!(register(route()), Ok(()));
    assert_eq!(
        register(route().tool(ToolInfo::new("upload_avatar", "Store an avatar."))),
        refusal("POST /avatars cannot be a tool: it takes uploaded files")
    );
}

#[test]
fn a_route_with_a_file_in_its_body_schema_is_refused_only_as_a_tool() {
    let route = || {
        post("/avatars").request_schema_json(json!({
            "type": "object",
            "properties": { "avatar": { "type": "string", "format": "binary" }, "name": { "type": "string" } },
        }))
    };
    assert_eq!(register(route()), Ok(()));
    assert_eq!(
        register(route().tool(ToolInfo::new("upload_avatar", "Store an avatar."))),
        refusal("POST /avatars cannot be a tool: it takes uploaded files")
    );
}

#[test]
fn a_path_parameter_that_is_not_in_the_path_is_refused_only_as_a_tool() {
    let route = || {
        get("/users/{id}").params_schema_json(json!({
            "type": "object",
            "properties": { "user_id": { "type": "string", "source": "path" } },
        }))
    };
    assert_eq!(register(route()), Ok(()));
    assert_eq!(
        register(route().tool(ToolInfo::new("get_user", "Return one user."))),
        refusal("GET /users/{id} cannot be a tool: the path has no placeholder for the path parameter `user_id`")
    );
}

#[test]
fn a_connect_or_trace_route_is_refused_as_a_tool() {
    for (method, message) in [
        (
            Method::Connect,
            "CONNECT /users cannot be a tool: a tool call cannot stand for a CONNECT request",
        ),
        (
            Method::Trace,
            "TRACE /users cannot be a tool: a tool call cannot stand for a TRACE request",
        ),
    ] {
        let route = RouteBuilder::new(method, "/users").tool(ToolInfo::new("users", "Reach the users."));
        assert_eq!(register(route), refusal(message));
    }
}

#[test]
fn a_placeholder_that_is_also_a_query_parameter_is_refused_only_as_a_tool() {
    let route = || {
        get("/users/{id}").params_schema_json(json!({
            "type": "object",
            "properties": { "id": { "type": "string", "source": "query" } },
        }))
    };
    assert_eq!(register(route()), Ok(()));
    assert_eq!(
        register(route().tool(ToolInfo::new("get_user", "Return one user."))),
        refusal(
            "GET /users/{id} cannot be a tool: `id` is both a path placeholder and a query parameter; rename one of \
             them"
        )
    );
}

#[test]
fn a_parameter_type_without_a_string_form_is_refused_only_as_a_tool() {
    let route = || {
        get("/users").params_schema_json(json!({
            "type": "object",
            "properties": { "limit": { "type": ["integer", "null"], "source": "query" } },
        }))
    };
    assert_eq!(register(route()), Ok(()));
    let message = register(route().tool(ToolInfo::new("list_users", "List the users.")))
        .expect_err("no query string can satisfy the schema");
    assert!(
        message.starts_with("GET /users: the query schema cannot be used in a tool: "),
        "{message}"
    );
}

#[test]
fn a_name_in_the_path_and_the_body_is_refused_only_for_a_flattened_input() {
    let route = |tool: ToolInfo| {
        put("/users/{id}")
            .request_schema_json(json!({
                "type": "object",
                "properties": { "id": { "type": "string" }, "name": { "type": "string" } },
            }))
            .tool(tool)
    };
    let tool = ToolInfo::new("replace_user", "Replace one user.");
    assert_eq!(register(route(tool.clone())), Ok(()));
    let message = register(route(tool.flatten_input(true))).expect_err("two members are named `id`");
    assert!(message.starts_with("PUT /users/{id}: `id` is both a "), "{message}");
}

/// The tool does not show the API key, so its parameter cannot collide with a member of the body.
#[test]
fn the_api_key_parameters_of_the_route_are_not_part_of_the_tool() {
    for (source, config) in [
        ("header", ApiKeyConfig::from_keys(["key"]).with_header_name("Token")),
        ("query", ApiKeyConfig::from_keys(["key"]).with_query_parameter("token")),
    ] {
        let route = post("/users")
            .params_schema_json(json!({
                "type": "object",
                "properties": { "token": { "type": "string", "source": source } },
            }))
            .request_schema_json(json!({
                "type": "object",
                "properties": { "token": { "type": "string" } },
            }))
            .tool(ToolInfo::new("create_user", "Create a user.").flatten_input(true));
        let message = register(route.clone()).expect_err("two members are named `token`");
        assert!(
            message.starts_with("POST /users: `token` is both a "),
            "{source}: {message}"
        );
        assert_eq!(register(route.api_key_auth(config)), Ok(()), "{source}");
    }
}

#[tokio::test]
async fn a_tool_name_of_two_routes_is_an_error_of_the_build_with_both_routes() {
    let duplicate = || {
        app(
            ServerConfig::default(),
            [
                get("/users").tool(ToolInfo::new("users", "List the users.")),
                get("/teams").tool(ToolInfo::new("teams", "List the teams.")),
                post("/users").tool(ToolInfo::new("users", "Create a user.")),
            ],
        )
    };
    for outcome in [
        duplicate().into_router().map(drop),
        duplicate().into_router_and_config().map(drop),
        duplicate().run().await,
    ] {
        let error = outcome.expect_err("two routes have the tool name `users`");
        assert!(matches!(error, AppError::Server(_)), "{error}");
        assert_eq!(
            error.to_string(),
            "Failed to build server: tool name `users` is used by GET /users and POST /users"
        );
    }
}

#[test]
fn tool_names_that_differ_only_in_case_are_different() {
    let routes = [
        get("/users").tool(ToolInfo::new("users", "List the users.")),
        post("/users").tool(ToolInfo::new("Users", "Create a user.")),
    ];
    assert!(app(ServerConfig::default(), routes).into_router().is_ok());
}

#[test]
fn an_api_key_parameter_of_the_server_does_not_refuse_the_build() {
    for (source, config) in [
        ("header", ApiKeyConfig::from_keys(["key"]).with_header_name("Token")),
        ("query", ApiKeyConfig::from_keys(["key"]).with_query_parameter("token")),
    ] {
        let config = ServerConfig {
            api_key_auth: Some(config),
            ..ServerConfig::default()
        };
        let route = get("/users")
            .params_schema_json(json!({
                "type": "object",
                "properties": { "token": { "type": "string", "source": source } },
                "required": ["token"],
            }))
            .tool(ToolInfo::new("list_users", "List the users."));
        let outcome = app(config, [route]).into_router().map(drop);
        assert!(outcome.is_ok(), "{source}: {outcome:?}");
    }
}

#[tokio::test]
async fn a_refused_route_is_not_served_and_a_tool_route_answers_http_requests() {
    let mut app = App::new();
    let refused = app.route(
        get("/refused").tool(ToolInfo::new("refused", "")),
        |_ctx: RequestContext| async { Ok(HttpResponse::new(StatusCode::OK)) },
    );
    assert!(refused.is_err());
    app.route(
        get("/users/{id}").tool(ToolInfo::new("get_user", "Return one user.")),
        |ctx: RequestContext| async move { Ok(HttpResponse::json(json!({ "id": ctx.path_param("id") }))) },
    )
    .expect("the tool metadata is valid");

    let client = test_client_from_app(app).expect("test client");
    let refused = client.get("/refused", None, None).await.expect("GET /refused");
    assert_eq!(refused.status, 404);
    let user = client.get("/users/7", None, None).await.expect("GET /users/7");
    assert_eq!(user.status, 200);
    assert_eq!(user.json().expect("json body"), json!({ "id": "7" }));
}

#[test]
fn unset_annotations_follow_the_method_of_the_route() {
    let info = ToolInfo::new("users", "Reach the users.");
    for (method, read_only, destructive, idempotent) in [
        (Method::Get, true, false, true),
        (Method::Head, true, false, true),
        (Method::Post, false, true, false),
        (Method::Put, false, true, false),
        (Method::Patch, false, true, false),
        (Method::Delete, false, true, false),
        (Method::Options, false, true, false),
    ] {
        let builder = RouteBuilder::new(method.clone(), "/users").tool(info.clone());
        assert_eq!(register(builder), Ok(()), "{method}");

        let route = Route {
            method,
            path: "/users".to_string(),
            ..Route::default()
        };
        let tool = RouteTool::from_route(&route, &info, &[], &[]).expect("the route can be a tool");
        let hints = tool.definition().annotations;
        assert_eq!(
            (hints.read_only_hint, hints.destructive_hint, hints.idempotent_hint),
            (read_only, destructive, idempotent),
            "{}",
            route.method
        );
    }
}
