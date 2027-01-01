defmodule Spikard.ResponseHeadersTest do
  use ExUnit.Case, async: true

  alias Spikard.Response
  alias Spikard.ResponseHeaders

  test "a header and a cookie that are set can be read from the returned response" do
    response = %Response{content: ~s({"a": 1}), headers: %{"x-id" => "1"}}

    changed =
      response
      |> ResponseHeaders.set_header("x-kind", "response")
      |> ResponseHeaders.set_cookie("session", "abc", http_only: true)

    assert changed.headers == %{"x-id" => "1", "x-kind" => "response", "set-cookie" => "session=abc; HttpOnly"}
    assert changed.content == response.content
    assert response.headers == %{"x-id" => "1"}
  end

  test "an unknown cookie option is an error that names it" do
    assert_raise ArgumentError, ~r/:maxage/, fn -> ResponseHeaders.set_cookie(%Response{}, "a", "1", maxage: 1) end
  end
end
