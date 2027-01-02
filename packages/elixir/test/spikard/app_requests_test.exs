defmodule Spikard.AppRequestsTest do
  @moduledoc """
  Sends requests to an app that `Spikard.App.run/1` serves in a VM of its own.
  """

  use ExUnit.Case, async: true

  @server Path.expand("../support/app_server.exs", __DIR__)
  @attempts 100
  @retry_ms 200

  setup_all do
    # Mix takes OTP applications that the project does not list off the code path.
    Mix.ensure_application!(:inets)
    Mix.ensure_application!(:crypto)
    {:ok, _started} = Application.ensure_all_started(:inets)

    port = free_port()
    code_paths = Path.join(Mix.Project.build_path(), "lib/*/ebin")

    server =
      Port.open({:spawn_executable, System.find_executable("elixir")}, [
        :exit_status,
        :stderr_to_stdout,
        args: ["-pa", code_paths, @server, Integer.to_string(port)],
        env: [{~c"SPIKARD_SERVER_PORT", false}]
      ])

    {:os_pid, pid} = Port.info(server, :os_pid)
    on_exit(fn -> System.cmd("kill", ["-KILL", Integer.to_string(pid)], stderr_to_stdout: true) end)
    wait_for_server(server, port, @attempts, "")

    %{url: "http://127.0.0.1:#{port}"}
  end

  test "a handler reads the path, the query, a header and a cookie", %{url: url} do
    headers = [{"X-Request-Source", "cli"}, {"Cookie", "session=abc"}]

    assert {200, _headers, body} = get(url <> "/items/a-7?tag=new", headers)

    assert Jason.decode!(body) == %{
             "id" => "a-7",
             "tag" => "new",
             "source" => "cli",
             "session" => "abc",
             "method" => "GET",
             "path" => "/items/a-7"
           }
  end

  test "a value that the request leaves out is nil", %{url: url} do
    assert {200, _headers, body} = get(url <> "/items/a-7")
    assert %{"tag" => nil, "source" => nil, "session" => nil} = Jason.decode!(body)
  end

  for method <- [:post, :delete] do
    test "a #{method} handler receives the parsed body and its bytes", %{url: url} do
      order = ~s({"sku": "a-1", "quantity": 2})

      assert {200, _headers, body} = send_json(unquote(method), url <> "/orders", order)
      assert Jason.decode!(body) == %{"body" => %{"sku" => "a-1", "quantity" => 2}, "raw_body" => order}
    end

    test "the core rejects a #{method} body that the schema of the route excludes", %{url: url} do
      for order <- [~s({"sku": "a-1"}), ~s({"sku": "a-1", "quantity": "two"})] do
        assert {422, _headers, body} = send_json(unquote(method), url <> "/orders", order)
        assert error_locations(body) == [["body", "quantity"]]
      end
    end
  end

  test "the middleware of a route applies to that route", %{url: url} do
    assert {200, _headers, _body} = send_json(:put, url <> "/limited", ~s({"a": 1}))
    assert {413, _headers, _body} = send_json(:put, url <> "/limited", ~s({"a": "more than 16 bytes"}))
  end

  test "an API key and a request ID of a route apply to that route", %{url: url} do
    assert {401, _headers, _body} = get(url <> "/guarded")
    assert {401, _headers, _body} = get(url <> "/guarded", [{"X-Route-Key", "wrong"}])

    assert {200, headers, "guarded"} = get(url <> "/guarded", [{"X-Route-Key", "route-key"}])
    assert {_name, [_ | _]} = List.keyfind(headers, ~c"x-request-id", 0)

    assert {200, headers, _body} = get(url <> "/items/a-7")
    refute List.keymember?(headers, ~c"x-request-id", 0)
  end

  test "the core requires a token on a route with JWT authentication", %{url: url} do
    assert {401, _headers, _body} = get(url <> "/token")
  end

  test "a handler reads the claims that the core verified and the validated parameters", %{url: url} do
    claims = %{"sub" => "user-1", "exp" => System.os_time(:second) + 300, "tenant" => "acme"}
    headers = [{"Authorization", "Bearer " <> token(claims)}, {"X-Request-Source", "cli"}, {"Cookie", "session=abc"}]

    assert {200, _headers, body} = get(url <> "/context/7?limit=3", headers)

    assert %{"claims" => ^claims, "request_id" => nil, "validated_params" => params} = Jason.decode!(body)
    assert params == %{"id" => 7, "limit" => 3, "x_request_source" => "cli", "session" => "abc"}
  end

  test "a handler reads the request ID and every value of a header", %{url: url} do
    headers = [{"X-Request-ID", "trace-1"}, {"X-Tag", "a"}, {"X-Tag", "b"}]

    assert {200, _headers, body} = get(url <> "/context", headers)

    assert %{"claims" => nil, "request_id" => "trace-1", "validated_params" => nil, "headers_multi" => multi} =
             Jason.decode!(body)

    assert Enum.sort(multi["x-tag"]) == ["a", "b"]
  end

  test "the core refuses a request without the role of the route", %{url: url} do
    assert {403, _headers, _body} = get(url <> "/role", [{"authorization", "Bearer " <> token_without_role()}])
  end

  test "the core limits the rate of a route", %{url: url} do
    assert {200, _headers, _body} = get(url <> "/rate")
    assert {429, _headers, _body} = get(url <> "/rate")
  end

  test "the core adds the CORS headers of a route", %{url: url} do
    origin = {"Origin", "https://example.com"}

    assert {200, headers, _body} = get(url <> "/cors", [origin])
    assert List.keymember?(headers, ~c"access-control-allow-origin", 0)

    assert {403, _headers, _body} = get(url <> "/cors", [{"Origin", "https://example.org"}])
  end

  test "the core compresses the responses of a route", %{url: url} do
    accept = [{"Accept-Encoding", "gzip"}]

    assert {200, headers, _body} = get(url <> "/compressed", accept)
    assert {~c"content-encoding", ~c"gzip"} in headers

    assert {200, headers, _body} = get(url <> "/items/a-7", accept)
    refute List.keymember?(headers, ~c"content-encoding", 0)
  end

  test "the core checks the parameters against the schema of the route", %{url: url} do
    headers = [{"X-Request-Source", "cli"}, {"Cookie", "session=abc"}]

    assert {200, _headers, "accepted"} = get(url <> "/checked/7?limit=3", headers)
    assert {422, _headers, body} = get(url <> "/checked/seven?limit=many")

    assert error_locations(body) == [
             ["cookie", "session"],
             ["headers", "x-request-source"],
             ["path", "id"],
             ["query", "limit"]
           ]
  end

  test "a response struct sets the status, the headers and the body", %{url: url} do
    assert {201, headers, body} = get(url <> "/response")
    assert {~c"x-kind", ~c"response"} in headers
    assert Jason.decode!(body) == %{"created" => true}
  end

  test "the client receives the header and the cookie that are set on a response", %{url: url} do
    assert {201, headers, body} = get(url <> "/headers")
    assert {~c"x-kind", ~c"response"} in headers
    assert {~c"set-cookie", ~c"session=abc; Max-Age=60; Path=/; Secure; HttpOnly; SameSite=Lax"} in headers
    assert Jason.decode!(body) == %{"created" => true}
  end

  test "a handler that fails gives a 500 problem without the cause and the server keeps running", %{url: url} do
    for path <- ["/raise", "/throw", "/exit", "/invalid"] do
      assert {500, headers, body} = get(url <> path)
      assert {~c"content-type", ~c"application/problem+json" ++ _parameters} = List.keyfind(headers, ~c"content-type", 0)
      assert %{"status" => 500, "title" => "Internal Server Error"} = Jason.decode!(body)
      refute body =~ "refused"
      refute body =~ "status_code"
      assert {200, _headers, _body} = get(url <> "/items/a-7")
    end
  end

  # An HS256 token that is signed with the secret of the JWT routes in app_server.exs.
  defp token(claims) do
    encode = &Base.url_encode64(Jason.encode!(&1), padding: false)
    signed = encode.(%{alg: "HS256", typ: "JWT"}) <> "." <> encode.(claims)
    signature = :crypto.mac(:hmac, :sha256, "a-secret-of-at-least-32-bytes-for-tests", signed)

    signed <> "." <> Base.url_encode64(signature, padding: false)
  end

  # An HS256 token that the server accepts and that names no role.
  defp token_without_role do
    encode = &Base.url_encode64(Jason.encode!(&1), padding: false)
    signed = encode.(%{alg: "HS256", typ: "JWT"}) <> "." <> encode.(%{sub: "user", exp: System.os_time(:second) + 60})
    signature = :crypto.mac(:hmac, :sha256, "a-secret-of-at-least-32-bytes-for-tests", signed)

    signed <> "." <> Base.url_encode64(signature, padding: false)
  end

  defp get(url, headers \\ []) do
    headers = for {name, value} <- headers, do: {to_charlist(name), to_charlist(value)}
    request(:get, {to_charlist(url), headers})
  end

  defp send_json(method, url, body), do: request(method, {to_charlist(url), [], ~c"application/json", body})

  defp request(method, request) do
    {:ok, {{_version, status, _reason}, headers, body}} = :httpc.request(method, request, [timeout: 5_000], body_format: :binary)

    {status, headers, body}
  end

  defp error_locations(body) do
    body |> Jason.decode!() |> Map.fetch!("errors") |> Enum.map(& &1["loc"]) |> Enum.sort()
  end

  defp free_port do
    {:ok, socket} = :gen_tcp.listen(0, ip: {127, 0, 0, 1})
    {:ok, port} = :inet.port(socket)
    :ok = :gen_tcp.close(socket)
    port
  end

  defp wait_for_server(_server, _port, 0, output), do: flunk("the server did not listen: #{output}")

  defp wait_for_server(server, port, attempts, output) do
    case :gen_tcp.connect({127, 0, 0, 1}, port, [], 1_000) do
      {:ok, socket} ->
        :gen_tcp.close(socket)

      {:error, _reason} ->
        receive do
          {^server, {:exit_status, status}} -> flunk("the server ended with status #{status}: #{output}")
          {^server, {:data, data}} -> wait_for_server(server, port, attempts, "#{output}#{data}")
        after
          @retry_ms -> wait_for_server(server, port, attempts - 1, output)
        end
    end
  end
end
