# Failures answered as RFC 9457 problem details.

# region: app
defmodule Orders do
  alias Spikard.Request

  @orders %{"1" => "open", "2" => "shipped"}

  def show(request) do
    case find(request) do
      nil -> not_found()
      status -> ok(%{status: status})
    end
  end

  def cancel(request) do
    case find(request) do
      nil ->
        not_found()

      "shipped" ->
        problem(409, "order-shipped", "Order Already Shipped", "A shipped order cannot be cancelled")

      _open ->
        ok(%{status: "cancelled"})
    end
  end

  defp find(request), do: Map.get(@orders, Request.path_param(request, "order_id"))

  defp not_found, do: problem(404, "no-order", "Order Not Found", "There is no such order")

  defp ok(content), do: %{status_code: 200, content: content, headers: %{}}

  defp problem(status, type, title, detail) do
    %{
      status_code: status,
      content: %{type: "https://example.com/problems/#{type}", title: title, status: status, detail: detail},
      headers: %{"content-type" => "application/problem+json"}
    }
  end
end

alias Spikard.{App, ServerConfig}

port = String.to_integer(System.get_env("PORT", "8000"))

app =
  App.new()
  |> App.config(%ServerConfig{port: port})
  |> App.get("/orders/{order_id}", &Orders.show/1)
  |> App.delete("/orders/{order_id}", &Orders.cancel/1)

# `run/1` returns when the server stops, and another value than `:ok` when it cannot start.
:ok = App.run(app)

# endregion
