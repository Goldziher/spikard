# Per-route authentication with a JWT, a role and an API key.

# region: app
alias Spikard.{ApiKeyAuthConfig, App, AuthorizationConfig, JwtAuthConfig, Method, RouteBuilder}

# `System.fetch_env!/1` stops the program when the variable is not set.
jwt = %JwtAuthConfig{secret: System.fetch_env!("JWT_SECRET")}
api_key = %ApiKeyAuthConfig{keys: [System.fetch_env!("API_KEY")], header_name: "x-api-key"}
admins = %AuthorizationConfig{required_roles: ["admin"]}

account = Method.get() |> RouteBuilder.new("/account") |> RouteBuilder.jwt_auth(jwt)

admin =
  Method.get()
  |> RouteBuilder.new("/admin")
  |> RouteBuilder.jwt_auth(jwt)
  |> RouteBuilder.authorization(admins)

report = Method.get() |> RouteBuilder.new("/report") |> RouteBuilder.api_key_auth(api_key)

app =
  App.new()
  |> App.route(account, fn _request -> %{status_code: 200, content: %{plan: "free"}, headers: %{}} end)
  |> App.route(admin, fn _request -> %{status_code: 200, content: %{users: 3}, headers: %{}} end)
  |> App.route(report, fn _request -> %{status_code: 200, content: %{orders: 12}, headers: %{}} end)

# `run/1` returns when the server stops, and another value than `:ok` when it cannot start.
:ok = App.run(app)

# endregion
