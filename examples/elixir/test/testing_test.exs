# region: test
Code.require_file("../testing/calculator.exs", __DIR__)

defmodule SpikardExamples.TestingTest do
  use ExUnit.Case, async: true

  # Runs the program on a free port, and stops it after the test. See `test/support/example_server.ex`.
  import SpikardExamples.ExampleServer

  test "the handler adds the numbers" do
    request = %Spikard.Request{body: %{"numbers" => [1, 2, 3]}}

    assert Calculator.add(request).content == %{sum: 6}
  end

  test "the route adds the numbers" do
    response = "testing" |> start() |> request(:post, "/sum", body: ~s({"numbers":[4,5]}))

    assert response.status == 200
    assert json(response) == %{"sum" => 9}
  end
end

# endregion
