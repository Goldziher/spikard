"""Handlers for `testing_data/openrpc_schemas/user_service.json`: a service with one user."""

# The methods have the signatures of the generated protocol, which documents them.
# ruff: noqa: ARG002, D101, D102

from __future__ import annotations

from uuid import UUID

from . import models
from .routes import Handlers, JsonRpcError, create_app

USER_ID = UUID("550e8400-e29b-41d4-a716-446655440000")


class ApiHandlers(Handlers):
    async def users_list(self, params: models.UsersListParams) -> models.UsersListResult:
        raise JsonRpcError.not_implemented("users.list")

    async def users_get_by_id(self, params: models.UsersGetByIdParams) -> models.User:
        if params.user_id != USER_ID:
            raise JsonRpcError(-32001, "User not found")
        return models.User(id=USER_ID, email="ada@example.com", name="Ada", role="admin", status="active")

    async def users_create(self, params: models.UsersCreateParams) -> models.User:
        raise JsonRpcError.not_implemented("users.create")

    async def users_update(self, params: models.UsersUpdateParams) -> models.User:
        raise JsonRpcError.not_implemented("users.update")

    async def users_delete(self, params: models.UsersDeleteParams) -> models.UsersDeleteResult:
        raise JsonRpcError.not_implemented("users.delete")

    async def users_update_profile(self, params: models.UsersUpdateProfileParams) -> models.UserProfile:
        raise JsonRpcError.not_implemented("users.updateProfile")

    async def users_change_password(self, params: models.UsersChangePasswordParams) -> models.UsersChangePasswordResult:
        raise JsonRpcError.not_implemented("users.changePassword")

    async def users_send_verification_email(
        self, params: models.UsersSendVerificationEmailParams
    ) -> models.UsersSendVerificationEmailResult:
        raise JsonRpcError.not_implemented("users.sendVerificationEmail")


app = create_app(ApiHandlers())
