# A request body checked against a JSON Schema.

# region: app
alias Spikard.{App, Method, RouteBuilder, ServerConfig}

order_schema = """
{
  "type": "object",
  "properties": {
    "item": {"type": "string", "minLength": 2},
    "quantity": {"type": "integer", "minimum": 1, "maximum": 100}
  },
  "required": ["item", "quantity"]
}
"""

create_order =
  Method.post()
  |> RouteBuilder.new("/orders")
  |> RouteBuilder.request_schema_json(order_schema)

port = String.to_integer(System.get_env("PORT", "8000"))

app =
  App.new()
  |> App.config(%ServerConfig{port: port})
  # An invalid body gets a 422 response and never reaches the handler.
  |> App.route(create_order, fn request -> %{status_code: 200, content: request.body, headers: %{}} end)

# `run/1` returns when the server stops, and another value than `:ok` when it cannot start.
:ok = App.run(app)

# endregion
