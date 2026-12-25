defmodule SpikardExamples.AuthTest do
  use ExUnit.Case, async: true

  import SpikardExamples.ExampleServer

  @token_seconds 60

  setup do
    %{jwt_secret: secret(), api_key: secret()}
  end

  test "a valid token reaches the handler", context do
    response = context |> start_app() |> request(:get, "/account", headers: bearer(context.jwt_secret, []))

    assert response.status == 200
    assert json(response) == %{"plan" => "free"}
  end

  test "a missing or forged token is rejected", context do
    port = start_app(context)

    missing = request(port, :get, "/account")
    assert missing.status == 401
    assert json(missing)["title"] == "Missing or invalid Authorization header"

    forged = request(port, :get, "/account", headers: bearer(secret(), ["admin"]))
    assert forged.status == 401
    assert json(forged)["title"] == "JWT validation failed"
  end

  test "the admin route requires the admin role", context do
    port = start_app(context)

    denied = request(port, :get, "/admin", headers: bearer(context.jwt_secret, ["member"]))
    assert denied.status == 403
    assert json(denied)["title"] == "Insufficient permissions"

    allowed = request(port, :get, "/admin", headers: bearer(context.jwt_secret, ["admin"]))
    assert allowed.status == 200
    assert json(allowed) == %{"users" => 3}
  end

  test "the report route requires the API key", context do
    port = start_app(context)

    missing = request(port, :get, "/report")
    assert missing.status == 401
    assert json(missing)["title"] == "Missing API key"

    wrong = request(port, :get, "/report", headers: [{"x-api-key", "wrong"}])
    assert wrong.status == 401
    assert json(wrong)["title"] == "Invalid API key"

    response = request(port, :get, "/report", headers: [{"x-api-key", context.api_key}])
    assert response.status == 200
    assert json(response) == %{"orders" => 12}
  end

  test "the app does not start without a secret" do
    {output, status} =
      System.cmd("elixir", arguments("auth"), env: [{"JWT_SECRET", nil}, {"API_KEY", nil}], stderr_to_stdout: true)

    assert status == 1
    assert output =~ "JWT_SECRET"
  end

  defp start_app(context) do
    start("auth", [{"JWT_SECRET", context.jwt_secret}, {"API_KEY", context.api_key}])
  end

  defp secret, do: 32 |> :crypto.strong_rand_bytes() |> Base.encode16()

  defp bearer(secret, roles) do
    claims = %{sub: "ada", exp: System.system_time(:second) + @token_seconds, roles: roles}
    signed = encode(%{alg: "HS256", typ: "JWT"}) <> "." <> encode(claims)
    signature = :hmac |> :crypto.mac(:sha256, secret, signed) |> Base.url_encode64(padding: false)
    [{"authorization", "Bearer #{signed}.#{signature}"}]
  end

  defp encode(part), do: part |> Jason.encode!() |> Base.url_encode64(padding: false)
end
