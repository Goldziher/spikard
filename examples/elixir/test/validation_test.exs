defmodule SpikardExamples.ValidationTest do
  use ExUnit.Case, async: true

  import SpikardExamples.ExampleServer

  test "a valid order reaches the handler" do
    response = "validation" |> start() |> request(:post, "/orders", body: ~s({"item":"tea","quantity":2}))

    assert response.status == 200
    assert json(response) == %{"item" => "tea", "quantity" => 2}
  end

  test "every invalid field is reported" do
    response = "validation" |> start() |> request(:post, "/orders", body: ~s({"item":"","quantity":0}))

    assert response.status == 422
    problem = json(response)
    assert problem["title"] == "Request Validation Failed"
    assert problem["detail"] == "2 validation errors in request"

    assert problem["errors"] |> Enum.map(&{&1["loc"], &1["type"]}) |> Enum.sort() == [
             {["body", "item"], "string_too_short"},
             {["body", "quantity"], "greater_than_equal"}
           ]
  end

  test "malformed JSON is a bad request" do
    response = "validation" |> start() |> request(:post, "/orders", body: ~s({"item":))

    assert response.status == 400
    assert json(response)["detail"] == "Invalid JSON in request body"
  end
end
