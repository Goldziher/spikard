"""Per-route authentication with a JWT, a role and an API key."""

# region: app
import os
import sys

from spikard import ApiKeyAuthConfig, App, AuthorizationConfig, JwtAuthConfig


def required_env(name: str) -> str:
    """Return an environment variable, or stop when it is not set."""
    value = os.environ.get(name)
    if not value:
        sys.exit(f"set the {name} environment variable")
    return value


jwt = JwtAuthConfig(enabled=True, algorithm="HS256", leeway=0, secret=required_env("JWT_SECRET"))
api_key = ApiKeyAuthConfig(enabled=True, keys=[required_env("API_KEY")], header_name="x-api-key")
admins = AuthorizationConfig(required_roles=["admin"])

app = App()


@app.get("/account", middleware={"jwt_auth": jwt})
async def account() -> dict[str, str]:
    """Answer any caller with a valid token."""
    return {"plan": "free"}


@app.get("/admin", middleware={"jwt_auth": jwt, "authorization": admins})
async def admin() -> dict[str, int]:
    """Answer a caller whose token has the admin role."""
    return {"users": 3}


@app.get("/report", middleware={"api_key_auth": api_key})
async def report() -> dict[str, int]:
    """Answer a caller with a valid API key."""
    return {"orders": 12}


if __name__ == "__main__":
    app.run()
# endregion
