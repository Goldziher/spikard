# Ruby concurrency

`App#run` starts a pool of Ruby threads. The Rust server accepts connections, validates requests and enforces timeouts on its own threads. A handler runs on a thread of the pool, one request at a time per thread. When every thread is busy, further requests wait until one is free or until their request timeout ends.

## Set the pool size

Pass `workers` to the constructor, for example `Spikard::App.new(workers: 32)`. It is a positive Integer; the default is
16. The `workers` field of `Spikard::ServerConfig` does not set the pool size and has no effect.

Threads hold the Ruby lock (GVL) in turn. More threads help handlers that wait for a database, a network call or `sleep`. They do not make CPU-bound Ruby code faster; run several processes for that.

## Write handlers for threads

- Handlers run at the same time. Guard shared state with a `Mutex`, or use a `Queue`.
- A thread serves many requests, so a value in `Thread.current[:name]` is still there for the next one.
- Give a connection pool at least as many connections as there are workers.

## Timeouts and errors

When a request times out or its client leaves, a handler that has started keeps running and occupies its thread until it returns. Set timeouts on the calls the handler makes. A request that has not reached a thread yet is dropped.

An exception in a handler, `exit` included, gives that request a 500 response with a fixed problem document. The exception and its backtrace go to `warn`, which writes to the error output. The worker continues. A handler that calls `Thread.exit` also gives a 500 response, and a new thread replaces the worker.

## Stop the server

Call `App#run` on the main thread. SIGINT and SIGTERM then stop the server after the open requests have their responses, and `App#run` returns. With `graceful_shutdown: false` in the configuration, a signal stops it at once.

An exception raised in the thread of `App#run`, for example by `Timeout.timeout`, stops the server at once. `App#run` ends its threads before it returns.
