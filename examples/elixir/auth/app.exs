# Per-route authentication with a JWT, a role and an API key.

# region: app
alias Spikard.{ApiKeyConfig, App, AuthorizationConfig, JwtConfig, JwtKeySource, ServerConfig}

# `System.fetch_env!/1` stops the program when the variable is not set. The secret needs at least 32 bytes.
jwt = %JwtConfig{key: JwtKeySource.secret(System.fetch_env!("JWT_SECRET"))}
api_key = %ApiKeyConfig{keys: [System.fetch_env!("API_KEY")], header_name: "x-api-key"}
admins = %AuthorizationConfig{required_roles: ["admin"]}

account = fn _request -> %{status_code: 200, content: %{plan: "free"}, headers: %{}} end
admin = fn _request -> %{status_code: 200, content: %{users: 3}, headers: %{}} end
report = fn _request -> %{status_code: 200, content: %{orders: 12}, headers: %{}} end

port = String.to_integer(System.get_env("PORT", "8000"))

app =
  App.new()
  |> App.config(%ServerConfig{port: port})
  |> App.get("/account", account, middleware: [jwt_auth: jwt])
  |> App.get("/admin", admin, middleware: [jwt_auth: jwt, authorization: admins])
  |> App.get("/report", report, middleware: [api_key_auth: api_key])

# `run/1` returns when the server stops, and another value than `:ok` when it cannot start.
:ok = App.run(app)

# endregion
