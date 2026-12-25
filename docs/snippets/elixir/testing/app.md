```elixir
Code.require_file("calculator.exs", __DIR__)

alias Spikard.App

App.new()
|> App.post("/sum", &Calculator.add/1)
|> App.run()
```
