defmodule SpikardExamples.ErrorHandlingTest do
  use ExUnit.Case, async: true

  import SpikardExamples.ExampleServer

  test "a known order is returned" do
    response = "error-handling" |> start() |> request(:get, "/orders/1")

    assert response.status == 200
    assert json(response) == %{"status" => "open"}
  end

  test "an unknown order is a not found problem" do
    response = "error-handling" |> start() |> request(:get, "/orders/9")

    assert response.status == 404
    assert response.content_type == "application/problem+json"

    assert json(response) == %{
             "type" => "https://example.com/problems/no-order",
             "title" => "Order Not Found",
             "status" => 404,
             "detail" => "There is no such order"
           }
  end

  test "the cancellation of a shipped order is a conflict" do
    port = start("error-handling")

    conflict = request(port, :delete, "/orders/2")
    assert conflict.status == 409
    assert conflict.content_type == "application/problem+json"
    assert json(conflict)["title"] == "Order Already Shipped"

    cancelled = request(port, :delete, "/orders/1")
    assert cancelled.status == 200
    assert json(cancelled) == %{"status" => "cancelled"}
  end
end
