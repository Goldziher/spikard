defmodule Spikard.RequestTest do
  use ExUnit.Case, async: true

  alias Spikard.Request

  @native %{
    "path_params" => %{"id" => "7"},
    "query_params" => %{"page" => 2},
    "headers" => %{"accept" => "text/plain"},
    "cookies" => %{"session" => "abc"},
    "body" => nil,
    "raw_body" => [0, 255, 10],
    "method" => "POST",
    "path" => "/items/7"
  }

  test "the raw body is a binary" do
    assert Request.from_native(@native).raw_body == <<0, 255, 10>>
    assert Request.from_native(%{@native | "raw_body" => []}).raw_body == ""
    assert Request.from_native(%{@native | "raw_body" => nil}).raw_body == nil
  end

  test "the accessors read one value by name" do
    request = Request.from_native(@native)

    assert Request.path_param(request, "id") == "7"
    assert Request.query_param(request, "page") == 2
    assert Request.header(request, "accept") == "text/plain"
    assert Request.cookie(request, "session") == "abc"
    assert Request.cookie(request, "absent") == nil
  end

  test "missing fields use the defaults of the struct" do
    assert Request.from_native(%{}) == %Request{}
  end
end
