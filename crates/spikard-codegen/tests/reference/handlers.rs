// The user's file of the project for `testing_data/openapi_schemas/user_crud.yaml`, with every
// operation implemented. The tests of the project have to pass with it.

use axum::http::StatusCode;
use serde::Serialize;
use serde::de::DeserializeOwned;
use spikard::{App, AppError, HandlerError, HandlerResult, HttpResponse, RequestContext};
use uuid::Uuid;

use super::models;
use super::routes::{Handlers, Security, build_app};

pub struct ApiHandlers;

fn reply(status: StatusCode, content: &impl Serialize) -> HandlerResult {
    let response = HttpResponse::json_from(content).map_err(HandlerError::internal)?;
    Ok(response.with_status(status))
}

fn no_content() -> HandlerResult {
    Ok(HttpResponse::new(StatusCode::NO_CONTENT))
}

fn body<T: DeserializeOwned>(context: &RequestContext) -> Result<T, HandlerError> {
    Ok(context.json()?)
}

fn user_id(context: &RequestContext) -> Result<Uuid, HandlerError> {
    let id = context.path_param("userId").and_then(|id| id.parse().ok());
    id.ok_or(HandlerError::HandlerStatus(StatusCode::NOT_FOUND))
}

fn user(id: Uuid) -> models::User {
    models::User {
        id,
        email: "ada@example.com".to_owned(),
        name: "Ada".to_owned(),
        role: models::UserRole::User,
        status: models::UserStatus::Active,
        phone: None,
        email_verified: None,
        last_login_at: None,
        created_at: None,
        updated_at: None,
        metadata: None,
    }
}

fn profile(id: Uuid, bio: Option<String>) -> models::UserProfile {
    models::UserProfile {
        id: None,
        user_id: Some(id),
        bio,
        avatar: None,
        location: None,
        website: None,
        birth_date: None,
        social_links: None,
        preferences: None,
    }
}

impl Handlers for ApiHandlers {
    async fn list_users(&self, _context: RequestContext) -> HandlerResult {
        let users = models::ListUsersResponse200 {
            data: Some(vec![user(Uuid::nil())]),
            pagination: None,
        };
        reply(StatusCode::OK, &users)
    }

    async fn create_user(&self, context: RequestContext) -> HandlerResult {
        let input: models::CreateUserInput = body(&context)?;
        let created = models::User {
            email: input.email,
            name: input.name,
            phone: input.phone,
            ..user(Uuid::nil())
        };
        reply(StatusCode::CREATED, &created)
    }

    async fn get_user_by_id(&self, context: RequestContext) -> HandlerResult {
        reply(StatusCode::OK, &user(user_id(&context)?))
    }

    async fn update_user(&self, context: RequestContext) -> HandlerResult {
        let input: models::UpdateUserInput = body(&context)?;
        let mut updated = user(user_id(&context)?);
        updated.name = input.name.unwrap_or(updated.name);
        reply(StatusCode::OK, &updated)
    }

    async fn delete_user(&self, _context: RequestContext) -> HandlerResult {
        no_content()
    }

    async fn get_user_profile(&self, context: RequestContext) -> HandlerResult {
        reply(StatusCode::OK, &profile(user_id(&context)?, None))
    }

    async fn update_user_profile(&self, context: RequestContext) -> HandlerResult {
        let input: models::UpdateProfileInput = body(&context)?;
        reply(StatusCode::OK, &profile(user_id(&context)?, input.bio))
    }

    async fn login(&self, _context: RequestContext) -> HandlerResult {
        let token = models::AuthToken {
            access_token: Some("an-opaque-token".to_owned()),
            token_type: Some(models::AuthTokenTokenType::Bearer),
            expires_in: Some(60),
            refresh_token: None,
        };
        reply(StatusCode::OK, &token)
    }

    async fn logout(&self, _context: RequestContext) -> HandlerResult {
        no_content()
    }
}

/// What the runtime needs to check credentials, from the environment.
///
/// # Errors
///
/// Fails when a variable is not set.
pub fn security() -> Result<Security, AppError> {
    Ok(Security {
        bearer_auth: spikard::JwtConfig::from_secret(required("BEARER_AUTH_JWT_SECRET")?),
    })
}

fn required(variable: &str) -> Result<String, AppError> {
    std::env::var(variable)
        .ok()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| AppError::Server(format!("set the environment variable {variable}")))
}

/// The application that these handlers serve.
///
/// # Errors
///
/// Fails when a route cannot be registered.
pub fn app(security: &Security) -> Result<App, AppError> {
    build_app(ApiHandlers, security)
}
