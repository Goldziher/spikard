defmodule SpikardExamples.ExampleServer do
  @moduledoc "Runs an example on a free port and calls it over HTTP."

  @host ~c"127.0.0.1"
  @examples Path.expand("../..", __DIR__)
  @startup_ms 60_000
  @poll_ms 50
  @request_ms 20_000

  @doc "The arguments that make `elixir` run an example with the compiled dependencies of this project."
  def arguments(topic) do
    paths = Mix.Project.build_path() |> Path.join("lib/*/ebin") |> Path.wildcard()
    Enum.flat_map(paths, &["-pa", &1]) ++ [Path.join([@examples, topic, "app.exs"])]
  end

  @doc "Start an example, wait until it accepts connections, and stop it after the test. Returns its port."
  def start(topic, env \\ []) do
    port = free_port()
    env = [{"SPIKARD_SERVER_PORT", Integer.to_string(port)} | env]

    process =
      Port.open({:spawn_executable, System.find_executable("elixir")}, [
        :binary,
        :exit_status,
        :stderr_to_stdout,
        args: arguments(topic),
        env: Enum.map(env, fn {name, value} -> {to_charlist(name), to_charlist(value)} end)
      ])

    {:os_pid, pid} = Port.info(process, :os_pid)
    ExUnit.Callbacks.on_exit(fn -> System.cmd("kill", ["-KILL", "#{pid}"], stderr_to_stdout: true) end)
    wait_until_ready(process, port, System.monotonic_time(:millisecond) + @startup_ms, "")
    port
  end

  @doc "Send one request. Returns the status, the content type and the body."
  def request(port, method, path, options \\ []) do
    url = "http://#{@host}:#{port}#{path}"
    headers = for {name, value} <- options[:headers] || [], do: {to_charlist(name), to_charlist(value)}

    request =
      case options[:body] do
        nil -> {url, headers}
        body -> {url, headers, ~c"application/json", body}
      end

    {:ok, {{_version, status, _reason}, received, body}} =
      :httpc.request(method, request, [timeout: @request_ms], body_format: :binary)

    content_type = for {~c"content-type", value} <- received, do: to_string(value)
    %{status: status, content_type: List.first(content_type), body: body}
  end

  @doc "Decode the body of a response."
  def json(response), do: Jason.decode!(response.body)

  defp free_port do
    {:ok, probe} = :gen_tcp.listen(0, ip: {127, 0, 0, 1})
    {:ok, port} = :inet.port(probe)
    :ok = :gen_tcp.close(probe)
    port
  end

  defp wait_until_ready(process, port, deadline, output) do
    receive do
      {^process, {:data, data}} -> wait_until_ready(process, port, deadline, output <> data)
      {^process, {:exit_status, status}} -> raise "the example exited with #{status} before it was ready\n#{output}"
    after
      @poll_ms ->
        case :gen_tcp.connect(@host, port, []) do
          {:ok, socket} ->
            :gen_tcp.close(socket)

          {:error, reason} ->
            if System.monotonic_time(:millisecond) > deadline,
              do: raise("the example did not start in time (#{reason})\n#{output}")

            wait_until_ready(process, port, deadline, output)
        end
    end
  end
end
