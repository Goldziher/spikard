//! Handlers for `testing_data/openrpc_schemas/user_service.json`: a service with one user.

use super::models;
use super::routes::{Handlers, JsonRpcError};

const USER_ID: &str = "550e8400-e29b-41d4-a716-446655440000";

pub struct ApiHandlers;

impl Handlers for ApiHandlers {
    async fn users_list(&self, _params: models::UsersListParams) -> Result<models::UsersListResult, JsonRpcError> {
        Err(JsonRpcError::not_implemented("users.list"))
    }

    async fn users_get_by_id(&self, params: models::UsersGetByIdParams) -> Result<models::User, JsonRpcError> {
        if params.user_id.to_string() != USER_ID {
            return Err(JsonRpcError::new(-32001, "User not found"));
        }
        serde_json::from_value(serde_json::json!({
            "id": USER_ID,
            "email": "ada@example.com",
            "name": "Ada",
            "role": "admin",
            "status": "active",
        }))
        .map_err(|error| JsonRpcError::new(-32603, error.to_string()))
    }

    async fn users_create(&self, _params: models::UsersCreateParams) -> Result<models::User, JsonRpcError> {
        Err(JsonRpcError::not_implemented("users.create"))
    }

    async fn users_update(&self, _params: models::UsersUpdateParams) -> Result<models::User, JsonRpcError> {
        Err(JsonRpcError::not_implemented("users.update"))
    }

    async fn users_delete(
        &self,
        _params: models::UsersDeleteParams,
    ) -> Result<models::UsersDeleteResult, JsonRpcError> {
        Err(JsonRpcError::not_implemented("users.delete"))
    }

    async fn users_update_profile(
        &self,
        _params: models::UsersUpdateProfileParams,
    ) -> Result<models::UserProfile, JsonRpcError> {
        Err(JsonRpcError::not_implemented("users.updateProfile"))
    }

    async fn users_change_password(
        &self,
        _params: models::UsersChangePasswordParams,
    ) -> Result<models::UsersChangePasswordResult, JsonRpcError> {
        Err(JsonRpcError::not_implemented("users.changePassword"))
    }

    async fn users_send_verification_email(
        &self,
        _params: models::UsersSendVerificationEmailParams,
    ) -> Result<models::UsersSendVerificationEmailResult, JsonRpcError> {
        Err(JsonRpcError::not_implemented("users.sendVerificationEmail"))
    }
}

/// The generated dispatcher, served by the package.
#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::Request;
    use serde_json::{Value, json};
    use spikard::testing::TestServer;

    use super::super::routes::build_app;
    use super::{ApiHandlers, USER_ID};

    /// The status and the body of the answer to `message`.
    async fn send(message: &Value) -> (u16, Vec<u8>) {
        let application = build_app(ApiHandlers).expect("an application");
        let server = TestServer::from_app(application).expect("a test server");
        let request = Request::post("/rpc")
            .header("content-type", "application/json")
            .body(Body::from(message.to_string()))
            .expect("a request");
        let answer = server.call(request).await.expect("an answer");
        (answer.status, answer.body)
    }

    async fn call(method: &str, params: Value) -> Value {
        let (status, body) = send(&json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params })).await;
        assert_eq!(status, 200);
        serde_json::from_slice(&body).expect("JSON")
    }

    #[tokio::test]
    async fn answers_with_a_result() {
        let answer = call("users.getById", json!({ "userId": USER_ID })).await;
        assert_eq!(answer["result"]["id"], USER_ID);
        assert_eq!(answer["result"]["name"], "Ada");
    }

    #[tokio::test]
    async fn answers_with_errors() {
        let unknown = json!({ "userId": "00000000-0000-4000-8000-000000000001" });
        assert_eq!(call("users.getById", unknown).await["error"]["code"], -32001);
        assert_eq!(call("users.getById", json!({})).await["error"]["code"], -32602);
        assert_eq!(call("users.missing", json!({})).await["error"]["code"], -32601);
    }

    #[tokio::test]
    async fn does_not_answer_a_notification() {
        let message = json!({ "jsonrpc": "2.0", "method": "users.getById", "params": { "userId": USER_ID } });
        assert_eq!(send(&message).await, (204, Vec::new()));
    }
}
