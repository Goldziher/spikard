defmodule Spikard.AppSupervisionTest do
  @moduledoc """
  Runs supervised servers in the VM of the tests and checks how they schedule, end and isolate handlers.
  """

  use ExUnit.Case, async: true

  import ExUnit.CaptureLog

  alias Spikard.{App, Server, ServerConfig}

  @moduletag capture_log: true

  @client_timeout_ms 10_000
  @poll_attempts 200
  @poll_ms 10

  setup_all do
    # Mix takes OTP applications that the project does not list off the code path.
    for application <- [:inets, :logger] do
      Mix.ensure_application!(application)
      {:ok, _started} = Application.ensure_all_started(application)
    end

    :ok
  end

  test "a supervisor starts the server and stops it with its port" do
    port = free_port()
    app = app(port, &App.get(&1, "/", fn _request -> reply("ready") end))

    assert {:ok, supervisor} = Supervisor.start_link([{App, app: app}], strategy: :one_for_one)
    assert [{App, server, :worker, [App]}] = Supervisor.which_children(supervisor)
    assert is_pid(server)
    assert {200, _headers, "ready"} = get(port, "/")

    assert Supervisor.stop(supervisor) == :ok
    assert :gen_tcp.connect({127, 0, 0, 1}, port, []) == {:error, :econnrefused}
  end

  test "a supervisor restarts a server that was killed" do
    port = free_port()
    app = app(port, &App.get(&1, "/", fn _request -> reply("ready") end))
    kills = 3

    # Each kill may use one restart. A start that fails uses another one and ends the supervisor.
    assert {:ok, supervisor} =
             Supervisor.start_link([{App, app: app, name: :restarted}],
               strategy: :one_for_one,
               max_restarts: kills,
               max_seconds: 60
             )

    for _ <- 1..kills do
      killed = child(supervisor)
      monitor = Process.monitor(killed)
      Process.exit(killed, :kill)
      assert_receive {:DOWN, ^monitor, :process, ^killed, :killed}

      wait_until(fn -> child(supervisor) not in [killed, :restarting, :undefined] end)
      assert {200, _headers, "ready"} = get(port, "/")
    end

    assert Supervisor.stop(supervisor) == :ok
  end

  test "child_spec takes the name and the shutdown of the server" do
    app = App.new()

    assert App.child_spec(app: app) == %{id: App, start: {App, :start_link, [[app: app]]}, shutdown: 30_000}

    assert App.child_spec(app: app, name: :api, shutdown: 5_000) == %{
             id: :api,
             start: {App, :start_link, [[app: app, name: :api]]},
             shutdown: 5_000
           }
  end

  test "start_link needs an app and accepts no other option" do
    assert_raise KeyError, fn -> App.start_link([]) end
    assert_raise ArgumentError, ~r/:port/, fn -> App.start_link(app: App.new(), port: 80) end
  end

  test "requests to one route run at the same time" do
    port = free_port()

    start_app(port, fn app ->
      App.get(app, "/slow", fn _request ->
        Process.sleep(500)
        reply(inspect(self()))
      end)
    end)

    {microseconds, bodies} =
      :timer.tc(fn ->
        1..2
        |> Enum.map(fn _ -> Task.async(fn -> get(port, "/slow") end) end)
        |> Enum.map(fn request ->
          assert {200, _headers, body} = Task.await(request, @client_timeout_ms)
          body
        end)
      end)

    assert microseconds >= 500_000
    assert microseconds < 800_000
    assert length(Enum.uniq(bodies)) == 2, "each request needs a process of its own"
  end

  test "a handler that exits, raises, throws or is killed fails only its own request" do
    port = free_port()

    failures = %{
      "exit" => fn -> exit(:boom) end,
      "normal" => fn -> exit(:normal) end,
      "raise" => fn -> raise "boom" end,
      "throw" => fn -> throw(:boom) end,
      "kill" => fn -> Process.exit(self(), :kill) end,
      "none" => fn -> reply("ready") end
    }

    server =
      start_app(port, fn app ->
        App.get(app, "/{failure}", fn request -> failures[Spikard.Request.path_param(request, "failure")].() end)
      end)

    for failure <- Map.keys(failures) -- ["none"] do
      assert {500, headers, body} = get(port, "/" <> failure)
      assert {~c"content-type", ~c"application/problem+json" ++ _parameters} = List.keyfind(headers, ~c"content-type", 0)
      assert %{"status" => 500, "title" => "Internal Server Error"} = Jason.decode!(body)
      refute body =~ "boom"
      assert {200, _headers, "ready"} = get(port, "/none")
    end

    assert_no_open_request(server)
  end

  test "the log has the cause of a failed request" do
    port = free_port()
    start_app(port, &App.get(&1, "/", fn _request -> %{"content" => "no status"} end))

    log = capture_log(fn -> assert {500, _headers, _body} = get(port, "/") end)

    assert log =~ "the handler returned an invalid response"
    assert log =~ "status_code"
  end

  test "the log has the reason of a request whose process ends without an error of its own" do
    for {reason, handler} <- [
          {":normal", fn _request -> exit(:normal) end},
          {":shutdown", fn _request -> exit(:shutdown) end},
          {"{:shutdown, :refused}", fn _request -> exit({:shutdown, :refused}) end},
          {":killed", fn _request -> Process.exit(self(), :kill) end}
        ] do
      port = free_port()
      start_app(port, &App.get(&1, "/", handler))

      log = capture_log(fn -> assert {500, _headers, _body} = get(port, "/") end)

      assert log =~ "the process of a request ended without a response: #{reason}"
    end
  end

  test "a handler that never answers gives a timeout and its process ends" do
    port = free_port()
    test = self()

    handler = fn _request ->
      # `trap_exit` shows that the process is killed and not asked to stop.
      Process.flag(:trap_exit, true)
      send(test, {:handler, self()})
      Process.sleep(:infinity)
    end

    server =
      start_app(port, fn app ->
        app
        |> App.get("/never", handler, middleware: [request_timeout: 1])
        |> App.get("/", fn _request -> reply("ready") end)
      end)

    request = Task.async(fn -> get(port, "/never") end)
    assert_receive {:handler, pid}, @client_timeout_ms
    monitor = Process.monitor(pid)

    # While the request is open the check below has something to find.
    assert map_size(:sys.get_state(server).calls) == 1

    assert {408, _headers, _body} = Task.await(request, @client_timeout_ms)
    assert_receive {:DOWN, ^monitor, :process, ^pid, :killed}, @client_timeout_ms
    assert_no_open_request(server)
    assert {200, _headers, "ready"} = get(port, "/")
  end

  test "the timeout of the server ends a handler of a route that sets none" do
    port = free_port()
    test = self()

    app =
      App.get(App.new(config: %ServerConfig{port: port, response_headers_timeout_ms: 1_000}), "/never", fn _request ->
        send(test, {:handler, self()})
        Process.sleep(:infinity)
      end)

    server = start_supervised!({App, app: app})

    request = Task.async(fn -> get(port, "/never") end)
    assert_receive {:handler, pid}, @client_timeout_ms
    monitor = Process.monitor(pid)

    assert {408, _headers, _body} = Task.await(request, @client_timeout_ms)
    assert_receive {:DOWN, ^monitor, :process, ^pid, :killed}, @client_timeout_ms
    assert_no_open_request(server)
  end

  test "a client that goes away ends the process of its request" do
    port = free_port()
    test = self()

    server =
      start_app(port, fn app ->
        App.get(app, "/never", fn _request ->
          send(test, {:handler, self()})
          Process.sleep(:infinity)
        end)
      end)

    {:ok, socket} = :gen_tcp.connect({127, 0, 0, 1}, port, [:binary, active: false])
    :ok = :gen_tcp.send(socket, "GET /never HTTP/1.1\r\nhost: localhost\r\n\r\n")
    assert_receive {:handler, pid}, @client_timeout_ms
    monitor = Process.monitor(pid)

    :ok = :gen_tcp.close(socket)

    assert_receive {:DOWN, ^monitor, :process, ^pid, :killed}, @client_timeout_ms
    assert_no_open_request(server)
  end

  test "a server that stops answers the open request first" do
    port = free_port()
    test = self()

    server =
      start_app(port, fn app ->
        App.get(app, "/slow", fn _request ->
          send(test, :started)
          Process.sleep(300)
          reply("finished")
        end)
      end)

    request = Task.async(fn -> get(port, "/slow") end)
    assert_receive :started, @client_timeout_ms

    assert GenServer.stop(server, :normal, @client_timeout_ms) == :ok
    assert {200, _headers, "finished"} = Task.await(request, @client_timeout_ms)
  end

  test "a port in use is an error of the start" do
    {:ok, socket} = :gen_tcp.listen(0, ip: {127, 0, 0, 1})
    {:ok, port} = :inet.port(socket)
    app = app(port, & &1)

    Process.flag(:trap_exit, true)
    assert {:error, reason} = App.start_link(app: app)
    assert is_binary(reason)
    assert App.run(app) == {:error, reason}
  end

  test "an invalid configuration is an error of the start and an exception of run" do
    app = App.config(App.new(), %ServerConfig{port: "eighty"})

    Process.flag(:trap_exit, true)
    assert {:error, %ArgumentError{message: reason}} = App.start_link(app: app)
    assert reason =~ "port"
    assert_raise ArgumentError, ~r/port/, fn -> App.run(app) end
  end

  test "run stops the server when its caller dies" do
    port = free_port()
    app = app(port, &App.get(&1, "/", fn _request -> reply("ready") end))
    caller = spawn(fn -> App.run(app) end)
    wait_until(fn -> listening?(port) end)

    Process.exit(caller, :kill)

    wait_until(fn -> not listening?(port) end)
  end

  test "run kills a server whose open request outlives its caller" do
    port = free_port()
    test = self()

    handler = fn _request ->
      send(test, {:handler, self()})
      Process.sleep(:infinity)
    end

    %App{registrations: [{route, ^handler}]} = App.get(App.new(), "/never", handler)
    definition = {[{route, 0}], {handler}, Jason.encode!(%{port: port})}
    caller = spawn(fn -> Server.run(definition, 100) end)
    wait_until(fn -> listening?(port) end)

    request = Task.async(fn -> get(port, "/never") end)
    assert_receive {:handler, pid}, @client_timeout_ms
    monitor = Process.monitor(pid)

    Process.exit(caller, :kill)

    assert_receive {:DOWN, ^monitor, :process, ^pid, _reason}, @client_timeout_ms
    assert {500, _headers, _body} = Task.await(request, @client_timeout_ms)
    refute listening?(port)
  end

  test "running servers leave the dirty CPU schedulers free" do
    for _ <- 1..:erlang.system_info(:dirty_cpu_schedulers), do: start_app(free_port(), & &1)

    # This NIF needs a dirty CPU scheduler.
    check = Task.async(fn -> App.into_router(App.new()) end)
    assert Task.await(check, @client_timeout_ms) == :ok
  end

  defp app(port, routes), do: routes.(App.new(config: %ServerConfig{port: port}))

  # Temporary, so that a server which a test stops is not started again.
  defp start_app(port, routes) do
    start_supervised!({App, app: app(port, routes)}, id: port, restart: :temporary)
  end

  defp child(supervisor) do
    [{_id, child, :worker, [App]}] = Supervisor.which_children(supervisor)
    child
  end

  defp reply(text), do: %{"status_code" => 200, "content" => text, "headers" => %{}}

  # The answer reaches the client before the server process handles the end of the task.
  defp assert_no_open_request(server) do
    wait_until(fn -> match?(%{calls: calls, monitors: monitors} when calls == %{} and monitors == %{}, :sys.get_state(server)) end)
    wait_until(fn -> Task.Supervisor.children(:sys.get_state(server).tasks) == [] end)
  end

  defp listening?(port) do
    case :gen_tcp.connect({127, 0, 0, 1}, port, []) do
      {:ok, socket} -> :gen_tcp.close(socket) == :ok
      {:error, _reason} -> false
    end
  end

  defp wait_until(condition, attempts \\ @poll_attempts)
  defp wait_until(_condition, 0), do: flunk("the condition did not become true")

  defp wait_until(condition, attempts) do
    unless condition.() do
      Process.sleep(@poll_ms)
      wait_until(condition, attempts - 1)
    end
  end

  defp get(port, path) do
    # A connection for each request, because httpc would queue requests on an open one.
    request = {~c"http://127.0.0.1:#{port}#{path}", [{~c"connection", ~c"close"}]}

    {:ok, {{_version, status, _reason}, headers, body}} = :httpc.request(:get, request, [timeout: @client_timeout_ms], body_format: :binary)

    {status, headers, body}
  end

  defp free_port do
    {:ok, socket} = :gen_tcp.listen(0, ip: {127, 0, 0, 1})
    {:ok, port} = :inet.port(socket)
    :ok = :gen_tcp.close(socket)
    port
  end
end
