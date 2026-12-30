"""Handlers for the Payments API of `testing_data/openapi_schemas`: every payment exists."""

# The methods have the signatures of the generated protocol, which documents them.
# ruff: noqa: ARG002, D101, D102, TC003

from __future__ import annotations

from uuid import UUID

from . import models
from .routes import Handlers, create_app


class ApiHandlers(Handlers):
    async def create_payment(
        self,
        body: models.Payment,
    ) -> None:
        return None

    async def get_payment(
        self,
        *,
        payment_id: UUID,
    ) -> models.Payment:
        return models.Payment(kind="card", amount=1.0, payer=models.Party(name="Ada"))


app = create_app(ApiHandlers())
