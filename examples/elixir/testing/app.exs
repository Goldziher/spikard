# An application whose handlers can be tested directly.

# region: app
Code.require_file("calculator.exs", __DIR__)

alias Spikard.App

app =
  App.new()
  |> App.post("/sum", &Calculator.add/1)

# `run/1` returns when the server stops, and another value than `:ok` when it cannot start.
:ok = App.run(app)

# endregion
