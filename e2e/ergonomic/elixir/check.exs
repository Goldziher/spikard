# Checks that `Spikard.App` applies its server configuration.
#
# Asserts that:
#
# - the server listens on the configured port, not on the default port 8000;
# - `enable_request_id` adds an `x-request-id` response header;
# - an option set to nil uses the core default, at the top level (`host`) and in a nested struct
#   (`api_key_auth.header_name`);
# - nulls inside the AsyncAPI document are kept;
# - an option with the wrong type raises an error that names the option.
#
# Exit 0 = pass. Run from e2e/elixir, which has the dependencies:
#     mix run ../ergonomic/elixir/check.exs

defmodule ErgonomicConfigCheck do
  alias Spikard.{ApiKeyConfig, App, AsyncApiConfig, ServerConfig}

  @attempts 60
  @retry_ms 250
  @api_key "ergonomic-check-key"
  @asyncapi_spec %{"info" => %{"x-unset" => nil}}

  def main do
    if System.get_env("SPIKARD_SERVER_PORT") do
      raise "unset SPIKARD_SERVER_PORT: the core prefers it to the configured port"
    end

    check_invalid_option()
    check_running_server()
    IO.puts("CONFIG CHECK PASS (elixir)")
  end

  defp check_invalid_option do
    app = App.config(App.new(), %ServerConfig{port: "not-a-port"})

    message =
      try do
        result = App.into_router(app)
        raise "an invalid port was accepted: #{inspect(result)}"
      rescue
        error in ErlangError -> Exception.message(error)
      end

    unless message =~ "invalid server configuration: port: " do
      raise "the error does not name the option: #{message}"
    end
  end

  defp check_running_server do
    port = free_port()

    # `host` and `header_name` are not optional in the core, so sending null for them is an error.
    config = %ServerConfig{
      host: nil,
      port: port,
      enable_request_id: true,
      api_key_auth: %ApiKeyConfig{keys: [@api_key], header_name: nil},
      asyncapi: %AsyncApiConfig{enabled: true, spec: Jason.encode!(@asyncapi_spec)}
    }

    spawn(fn ->
      App.new()
      |> App.config(config)
      |> App.get("/ping", fn _request ->
        %{"status_code" => 200, "content" => "pong", "headers" => %{}}
      end)
      |> App.run()
    end)

    base_url = "http://127.0.0.1:#{port}"
    response = get(base_url <> "/ping", [{"x-api-key", @api_key}], @attempts)

    unless response.status == 200 do
      raise "expected status 200, got #{response.status}"
    end

    unless match?([_request_id], Req.Response.get_header(response, "x-request-id")) do
      raise "enable_request_id had no effect: #{inspect(response.headers)}"
    end

    unauthenticated = get(base_url <> "/ping", [], @attempts)

    unless unauthenticated.status == 401 do
      raise "expected status 401 without an API key, got #{unauthenticated.status}"
    end

    document = get(base_url <> "/asyncapi.json", [{"x-api-key", @api_key}], @attempts)

    unless document.body == @asyncapi_spec do
      raise "the AsyncAPI document changed: #{inspect(document.body)}"
    end
  end

  defp free_port do
    {:ok, socket} = :gen_tcp.listen(0, ip: {127, 0, 0, 1})
    {:ok, port} = :inet.port(socket)
    :ok = :gen_tcp.close(socket)
    port
  end

  defp get(url, _headers, 0), do: raise("no server answered at #{url}")

  defp get(url, headers, attempts) do
    case Req.get(url, headers: headers, retry: false) do
      {:ok, response} ->
        response

      {:error, _reason} ->
        Process.sleep(@retry_ms)
        get(url, headers, attempts - 1)
    end
  end
end

ErgonomicConfigCheck.main()
# The server still runs in a process of its own. Stop the VM without waiting for it.
System.halt(0)
