defmodule SpikardExamples.HelloWorldTest do
  use ExUnit.Case, async: true

  import SpikardExamples.ExampleServer

  test "the route greets the name in the path" do
    response = "hello-world" |> start() |> request(:get, "/hello/Ada")

    assert response.status == 200
    assert json(response) == %{"message" => "Hello, Ada!"}
  end

  test "an unknown path is not found" do
    response = "hello-world" |> start() |> request(:get, "/goodbye/Ada")

    assert response.status == 404
    refute response.body =~ "Ada"
  end
end
