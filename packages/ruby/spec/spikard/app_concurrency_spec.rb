# frozen_string_literal: true

require "json"
require "net/http"
require "rbconfig"
require "socket"
require "timeout"

# Each example starts its own server process, because `App#run` blocks and the size of the pool differs.
RSpec.describe "The concurrency of Spikard::App" do
  let(:port) do
    server = TCPServer.new("127.0.0.1", 0)
    server.addr[1].tap { server.close }
  end

  # Start the server with `workers` threads, or the default when it is nil, and yield its process id and output.
  # `error` is where its error output goes.
  def serve(workers, env = {}, error: :err)
    script = File.expand_path("../support/concurrency_server.rb", __dir__)
    arguments = [port, workers].compact.map(&:to_s)
    output, input = IO.pipe
    pid = Process.spawn(
      {"SPIKARD_SERVER_PORT" => nil, **env},
      RbConfig.ruby,
      script,
      *arguments,
      out: input,
      err: error
    )
    input.close
    wait_for_port(pid)
    Timeout.timeout(60) { yield(pid, output) }
  ensure
    output&.close
    stop(pid) if pid
  end

  def wait_for_port(pid)
    Timeout.timeout(20) do
      TCPSocket.new("127.0.0.1", port).close
    rescue Errno::ECONNREFUSED
      raise "the server exited before it accepted a connection" if Process.wait(pid, Process::WNOHANG)

      sleep(0.1)
      retry
    end
  end

  def stop(pid)
    Process.kill("KILL", pid)
    Process.wait(pid)
  rescue Errno::ESRCH, Errno::ECHILD
    # The server had already exited.
  end

  def get(path)
    Net::HTTP.get_response(URI("http://127.0.0.1:#{port}#{path}"))
  end

  def seconds
    start = Process.clock_gettime(Process::CLOCK_MONOTONIC)
    yield
    Process.clock_gettime(Process::CLOCK_MONOTONIC) - start
  end

  it "answers a fast route while a handler sleeps" do
    serve(nil) do |_pid, output|
      get("/fast")
      slow = Thread.new { get("/slow") }
      expect(output.gets).to(eq("slow\n"))

      expect(seconds { expect(get("/fast").code).to(eq("200")) }).to(be < 0.2)
      expect(slow).to(be_alive)
      expect(slow.value.code).to(eq("200"))
    end
  end

  [1, 8].each do |workers|
    it "runs at most #{workers} handler(s) at the same time and answers every request" do
      serve(workers) do
        codes = Array.new(workers + 4) { Thread.new { get("/busy").code } }.map(&:value)

        expect(codes).to(all(eq("200")))
        expect(JSON.parse(get("/peak").body)).to(eq({"peak" => workers}))
      end
    end
  end

  %w[/exit /not-implemented /unanswerable].each do |path|
    it "answers 500 on #{path} and keeps its only worker" do
      serve(1) do
        response = get(path)

        expect(response.code).to(eq("500"))
        expect(JSON.parse(response.body)).to(
          include("status" => 500, "detail" => "The server failed to process the request")
        )
        expect(get("/fast").code).to(eq("200"))
      end
    end
  end

  it "writes the exception of a handler to the error output, not to the response" do
    serve(1, error: [:child, :out]) do |_pid, output|
      expect(get("/not-implemented").body).not_to(include("refused"))
      expect(output.gets).to(include("refused (NotImplementedError)"))
    end
  end

  it "replaces a worker whose thread a handler ends" do
    serve(1) do
      2.times { expect(get("/thread-exit").code).to(eq("500")) }

      expect(get("/fast").code).to(eq("200"))
    end
  end

  it "answers when the GC runs at every allocation" do
    serve(2) do
      codes = ["/stress", "/fast", "/fast", "/fast"].map { |path| get(path).code }

      expect(codes).to(all(eq("200")))
    end
  end

  %w[INT TERM].each do |signal|
    it "finishes an open request before it stops on SIG#{signal}" do
      serve(2) do |pid, output|
        slow = Thread.new { get("/slow") }
        expect(output.gets).to(eq("slow\n"))
        Process.kill(signal, pid)

        expect(slow.value.code).to(eq("200"))
        expect(output.gets).to(eq("stopped\n"))
        expect(Process.wait2(pid).last).to(be_success)
      end
    end
  end

  it "stops on a signal that comes as soon as it accepts connections" do
    serve(1) do |pid, output|
      Process.kill("TERM", pid)

      expect(output.gets).to(eq("stopped\n"))
      expect(Process.wait2(pid).last).to(be_success)
    end
  end

  it "waits for a request that takes longer than the time after which the signal is sent again" do
    serve(1) do |pid, output|
      slow = Thread.new { get("/slower") }
      expect(output.gets).to(eq("slower\n"))
      Process.kill("TERM", pid)

      expect(slow.value.code).to(eq("200"))
      expect(output.gets).to(eq("stopped\n"))
      expect(Process.wait2(pid).last).to(be_success)
    end
  end

  it "stops at once on SIGTERM without a graceful shutdown" do
    serve(1, {"GRACEFUL_SHUTDOWN" => "false"}) do |pid, _output|
      Process.kill("TERM", pid)

      expect(Process.wait2(pid).last.termsig).to(eq(Signal.list.fetch("TERM")))
    end
  end

  it "keeps running after a signal handler" do
    serve(2) do |pid, output|
      Process.kill("USR1", pid)

      expect(output.gets).to(eq("signal\n"))
      expect(get("/fast").code).to(eq("200"))
    end
  end

  it "stops at once and ends its threads when an exception interrupts it" do
    serve(2, {"RUN_SECONDS" => "2"}) do |_pid, output|
      endless = Thread.new do
        get("/forever")
      rescue EOFError, SystemCallError
        nil
      end

      expect(output.gets).to(eq("forever\n"))

      expect(output.gets).to(eq("timed out, 0 thread(s) left\n"))
      expect { get("/fast") }.to(raise_error(Errno::ECONNREFUSED))
      endless.join
    end
  end
end
