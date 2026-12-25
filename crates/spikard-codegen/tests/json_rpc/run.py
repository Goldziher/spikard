# ruff: noqa: D101, D102
"""Send the messages of the second argument to the project in the first one, and print the answers."""

import asyncio
import json
import logging
import pathlib
import sys

sys.dont_write_bytecode = True
sys.path[:0] = [sys.argv[1], str(pathlib.Path(__file__).parent / "stubs/python")]

from api import handlers, routes  # noqa: E402


class Implemented(handlers.ApiHandlers):
    async def ping(self):
        return "pong"

    async def repeat(self, params):
        return params.text

    async def deny(self):
        raise routes.JsonRpcError(-32001, "Denied", {"reason": "test"})

    async def crash(self):
        raise RuntimeError("a secret")

    async def note(self, params):
        pass


logging.disable()
app = handlers.app
if sys.argv[3] == "implemented":
    app = routes.create_app(Implemented())


async def answer(message):
    result = await app.handlers["/rpc"](message)
    if hasattr(result, "status_code"):
        return {"status": result.status_code}
    return result


print(json.dumps([asyncio.run(answer(message)) for message in json.loads(sys.argv[2])]))
