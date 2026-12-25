# A route that returns JSON and reads a path parameter.

# region: app
alias Spikard.{App, Request, ServerConfig}

port = String.to_integer(System.get_env("PORT", "8000"))

app =
  App.new()
  |> App.config(%ServerConfig{port: port})
  |> App.get("/hello/{name}", fn request ->
    %{status_code: 200, content: %{message: "Hello, #{Request.path_param(request, "name")}!"}, headers: %{}}
  end)

# `run/1` returns when the server stops, and another value than `:ok` when it cannot start.
:ok = App.run(app)

# endregion
