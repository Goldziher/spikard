"""Ergonomic-layer smoke server (Python / msgspec).

Exercises the ergonomic typed-handler + DTO API end-to-end: a typed handler
whose body is a msgspec.Struct, hydrated by the ergonomic layer, with request
validation delegated to the Rust core (invalid bodies -> 422 ProblemDetails).
"""

import sys

import msgspec

from spikard import App, Body, ServerConfig


class CreateUser(msgspec.Struct):
    name: str
    email: str
    age: int


# The check passes the port and expects the request ID header, which is off by default.
app = App(ServerConfig(port=int(sys.argv[1]), enable_request_id=True))


@app.post("/users")
async def create_user(user: Body[CreateUser]) -> CreateUser:
    # The ergonomic layer must hand us a real CreateUser instance.
    assert isinstance(user, CreateUser), f"expected CreateUser, got {type(user)!r}"
    return user


app.run()
