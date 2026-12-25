"""The user's file of the project for `testing_data/openapi_schemas/user_crud.yaml`.

Every operation is implemented, so the tests of the project have to pass with it.
"""

from __future__ import annotations

import os
from typing import Annotated
from uuid import UUID

import msgspec
from spikard import JwtAuthConfig

from . import models
from .routes import Handlers, Security, create_app


def _user(user_id: UUID, name: str = "Ada") -> models.User:
    return models.User(id=user_id, email="ada@example.com", name=name, role="user", status="active")


class ApiHandlers(Handlers):
    """The operations, without a store behind them."""

    async def list_users(
        self,
        *,
        page: Annotated[int, msgspec.Meta(ge=1)] | None,
        pageSize: Annotated[int, msgspec.Meta(le=100, ge=1)] | None,  # noqa: N803
        role: models.ListUsersRole | None,
        status: models.ListUsersStatus | None,
        sortBy: models.ListUsersSortBy | None,  # noqa: N803
    ) -> models.ListUsersResponse200:
        """One user."""
        return models.ListUsersResponse200(data=[_user(UUID(int=0))])

    async def create_user(
        self,
        body: models.CreateUserInput,
    ) -> models.User:
        """A user with the given name."""
        return _user(UUID(int=0), body.name)

    async def get_user_by_id(
        self,
        *,
        user_id: UUID,
    ) -> models.User:
        """The user with this id."""
        return _user(user_id)

    async def update_user(
        self,
        body: models.UpdateUserInput,
        *,
        user_id: UUID,
    ) -> models.User:
        """The user with the new name."""
        return _user(user_id, body.name or "Ada")

    async def delete_user(
        self,
        *,
        user_id: UUID,
    ) -> None:
        """Nothing to delete."""
        return None

    async def get_user_profile(
        self,
        *,
        user_id: UUID,
    ) -> models.UserProfile:
        """An empty profile."""
        return models.UserProfile(id=user_id)

    async def update_user_profile(
        self,
        body: models.UpdateProfileInput,
        *,
        user_id: UUID,
    ) -> models.UserProfile:
        """The profile with the new biography."""
        return models.UserProfile(id=user_id, bio=body.bio)

    async def login(
        self,
        body: models.LoginRequest,
    ) -> models.AuthToken:
        """A token that no operation accepts."""
        # The name of the attribute depends on the style of the models.
        return msgspec.convert({"accessToken": "an-opaque-token", "expiresIn": 60}, type=models.AuthToken)

    async def logout(self) -> None:
        """Nothing to forget."""
        return None


def _required(variable: str) -> str:
    value = os.environ.get(variable)
    if not value:
        raise RuntimeError(f"set the environment variable {variable}")
    return value


security = Security(
    bearer_auth=JwtAuthConfig(enabled=True, algorithm="HS256", leeway=0, secret=_required("BEARER_AUTH_JWT_SECRET")),
)


app = create_app(ApiHandlers(), security)

if __name__ == "__main__":
    app.run()
