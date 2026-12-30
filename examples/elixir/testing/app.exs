# An application whose handlers can be tested directly.

# region: app
Code.require_file("calculator.exs", __DIR__)

alias Spikard.{App, ServerConfig}

port = String.to_integer(System.get_env("PORT", "8000"))

app =
  App.new()
  |> App.config(%ServerConfig{port: port})
  |> App.post("/sum", &Calculator.add/1)

# `run/1` returns when the server stops, and another value than `:ok` when it cannot start.
:ok = App.run(app)

# endregion
