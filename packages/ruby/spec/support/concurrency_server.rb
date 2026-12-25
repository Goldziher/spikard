# frozen_string_literal: true

# The application that spec/spikard/app_concurrency_spec.rb starts: `ruby concurrency_server.rb PORT WORKERS`.
# It writes a line when a slow or endless handler starts, when a signal handler runs and when `App#run` returns.

require "timeout"

require_relative "../../lib/spikard"

$stdout.sync = true

RUNNING = Mutex.new
running = 0
peak = 0

workers = ARGV[1] && Integer(ARGV[1])
config = {port: Integer(ARGV.fetch(0)), graceful_shutdown: ENV["GRACEFUL_SHUTDOWN"] != "false"}
app = Spikard::App.new(config: config, workers: workers)

app.get("/fast") { {ok: true} }

app.get("/slow") do
  puts("slow")
  sleep(1)
  {ok: true}
end

app.get("/slower") do
  puts("slower")
  sleep(4)
  {ok: true}
end

app.get("/busy") do
  RUNNING.synchronize { peak = [peak, running += 1].max }
  sleep(0.2)
  RUNNING.synchronize { running -= 1 }
  {ok: true}
end

app.get("/peak") { {peak: peak} }

app.get("/exit") { exit }

app.get("/thread-exit") { Thread.exit }

app.get("/not-implemented") { raise NotImplementedError, "refused" }

app.get("/unanswerable") { {ratio: Float::NAN} }

app.get("/forever") do
  puts("forever")
  sleep
end

app.get("/stress") { {stress: GC.stress = true} }

trap("USR1") { puts("signal") }

# Timeout keeps a thread of its own once it was used.
threads = Timeout.timeout(1) { Thread.list.count }

begin
  ENV.key?("RUN_SECONDS") ? Timeout.timeout(Float(ENV.fetch("RUN_SECONDS"))) { app.run } : app.run
  puts("stopped")
rescue Timeout::Error
  puts("timed out, #{Thread.list.count - threads} thread(s) left")
end
