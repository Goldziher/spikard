# Checks that `Spikard.App` applies its server configuration.
#
# Asserts that:
#
# - the server listens on the configured port, not on the default port 8000;
# - `enable_request_id` adds an `x-request-id` response header;
# - an option with the wrong type raises an error that names the option.
#
# Exit 0 = pass. Run from e2e/elixir, which has the dependencies:
#     mix run ../ergonomic/elixir/check.exs

defmodule ErgonomicConfigCheck do
  alias Spikard.{App, ServerConfig}

  @attempts 60
  @retry_ms 250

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
    config = %ServerConfig{port: port, enable_request_id: true}

    spawn(fn ->
      App.new()
      |> App.config(config)
      |> App.get("/ping", fn _conn ->
        %{"status_code" => 200, "content" => "pong", "headers" => %{}}
      end)
      |> App.run()
    end)

    response = get("http://127.0.0.1:#{port}/ping", @attempts)

    unless response.status == 200 do
      raise "expected status 200, got #{response.status}"
    end

    unless match?([_request_id], Req.Response.get_header(response, "x-request-id")) do
      raise "enable_request_id had no effect: #{inspect(response.headers)}"
    end
  end

  defp free_port do
    {:ok, socket} = :gen_tcp.listen(0, ip: {127, 0, 0, 1})
    {:ok, port} = :inet.port(socket)
    :ok = :gen_tcp.close(socket)
    port
  end

  defp get(url, 0), do: raise("no server answered at #{url}")

  defp get(url, attempts) do
    case Req.get(url, retry: false) do
      {:ok, response} ->
        response

      {:error, _reason} ->
        Process.sleep(@retry_ms)
        get(url, attempts - 1)
    end
  end
end

ErgonomicConfigCheck.main()
# The server still occupies a dirty scheduler, so stop the VM explicitly.
System.halt(0)
