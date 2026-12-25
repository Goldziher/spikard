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

  test "the program fails when the port is in use" do
    {:ok, listener} = :gen_tcp.listen(0, ip: {127, 0, 0, 1})
    {:ok, port} = :inet.port(listener)

    {output, status} =
      System.cmd("elixir", arguments("hello-world"),
        env: [{"SPIKARD_SERVER_PORT", Integer.to_string(port)}],
        stderr_to_stdout: true
      )

    :ok = :gen_tcp.close(listener)
    assert status == 1
    assert output =~ "MatchError"
  end
end
