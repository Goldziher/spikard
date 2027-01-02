"""``App.provide`` recognises an async factory behind ``functools.partial``."""

import functools

import pytest

from spikard import App


class _AsyncFactory:
    async def __call__(self) -> str:
        return "value"


@pytest.mark.parametrize("factory", [_AsyncFactory(), functools.partial(_AsyncFactory())])
def test_a_sync_handler_cannot_take_an_async_factory(factory: object) -> None:
    app = App().provide("token", factory)

    def handler(token: str) -> str:
        return token

    with pytest.raises(ValueError, match="needs an async def handler"):
        app.add_route("GET", "/", handler)
