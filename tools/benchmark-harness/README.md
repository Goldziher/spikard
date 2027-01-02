# Benchmark harness

Runs the HTTP workloads in `testing_data/bench/workloads.json` against the Spikard benchmark apps, and
compares the apps of the Tier 1 bindings with the Rust app. ADR 0035 describes what it is for. The crate is
not published. It runs on Linux.

```sh
mise run bench:overhead                                         # every workload, all four apps
mise run bench:overhead -- --workload plain-text --duration 5
mise run bench:profile -- --lang python --workload json-echo-1kb
mise run bench:streams -- --workload sse-1000                   # what oha cannot drive, see below
mise run bench:smoke                                            # check the apps, record nothing
mise run bench:page                                             # render the tables of the docs page
mise run bench:test                                             # the tests of the harness
```

`bench:overhead` writes a result file for each app to `benchmark-results/overhead/<run id>/` and prints the
ratios. It takes about an hour and a half with the default settings.

`smoke` checks every response of every app, puts load on each app with one workload, and fails for one wrong
or missing response. It prints how many apps passed. It measures nothing, so it needs no cgroup.
The `apps` job of `.github/workflows/ci-bench.yaml` generates and builds the apps, runs `smoke`, and checks that
`smoke` rejects an app with a wrong response.

## Requirements

- The generated apps, built, and the file that lists them (`e2e/bench/apps.json`, or `--apps FILE`).
- [oha](https://github.com/hatoo/oha), which `mise.toml` pins, in `PATH`, or `--oha FILE`. The harness was written
  for version 1.17.
- cgroup v2 with Linux 5.19 or later, and systemd. The tasks start the harness with
  `systemd-run --user --scope --property=Delegate=yes`, because it needs a cgroup it may divide.
- For profiles: `perf` for Rust and TypeScript, `py-spy` for Python, `rbspy` for Ruby, and the permission to
  attach to a process (`kernel.perf_event_paranoid`, `kernel.yama.ptrace_scope`). A Rust app or binding
  that was stripped has no function names in the flamegraph.

## Apps

The harness runs exactly four apps: Rust, Python, TypeScript and Ruby. `alef e2e generate` writes them to
`e2e/bench/` together with the Rust e2e suite, and lists them in `e2e/bench/apps.json`. Do not edit them: the
generator is `crates/spikard-e2e-http/src/bench.rs`, with its templates in `templates/bench/`. alef does not
notice a change of the workload file or the templates, so generate them with the task that clears its cache first:

```sh
mise run bench:apps:generate
```

Every route becomes a handler as a user would write it, with the JSON Schemas of the workload file. Then build
the apps against the bindings of this checkout with `mise run bench:apps:build`, which runs these commands:

```sh
# The lock file of the workspace has the dependencies that the Python and TypeScript bindings are built with.
cp Cargo.lock e2e/bench/rust/Cargo.lock
cargo build --release --manifest-path e2e/bench/rust/Cargo.toml
uv sync --project e2e/bench/python --reinstall-package spikard
# The `build` script of the package does not write the index.js that the app imports.
pnpm install && pnpm --filter @spikard/node exec napi build --platform --release --dts index.native.d.ts
pnpm --dir e2e/bench/typescript install --ignore-workspace
# The crate of the Ruby binding is outside the workspace, so it does not get the release profile from there.
(cd packages/ruby && bundle install &&
  CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 CARGO_PROFILE_RELEASE_OPT_LEVEL=3 \
  CARGO_PROFILE_RELEASE_STRIP=true bundle exec rake compile)
(cd e2e/bench/ruby && bundle install)
```

What to know when you compare them:

- Every app has one server process with the default Tokio runtime of its binding.
- The Python app cannot read a query parameter it does not declare, so its `raw` routes with a query declare one
  string. The other apps validate nothing there.
- The Ruby binding has its own lock file, `packages/ruby/ext/spikard_rb/native/Cargo.lock`, so the versions of its
  dependencies can differ from those of the other apps. The published gem is built without the profile above.
- The Ruby binding runs handlers one at a time, so a wait in a handler holds up all other requests. Expect
  the runs of `wait-5ms` and `wait-50ms` with many connections to be slow, or invalid because requests time
  out.
- `package` of the TypeScript app is the directory of the binding in this checkout, which has its source as well.

An entry of `apps.json` looks like this:

```json
{
  "apps": [
    {
      "language": "python",
      "directory": "python",
      "command": [".venv/bin/python", "app.py"],
      "workers": 1,
      "package": ".venv/lib/python3.15/site-packages/spikard",
      "tool_versions": { "python": [".venv/bin/python", "--version"] },
      "cold_import": [".venv/bin/python", "cold_import.py"]
    }
  ]
}
```

- `directory` is relative to the file. Commands run in it, and `package` is relative to it.
- `command` starts the app on `127.0.0.1` at the port in the environment variable `PORT`. It must become the
  app. A wrapper such as `uv run` or `pnpm` stays the parent process, and a profiler would attach to it.
- All apps must have the same number of `workers`, which are server processes.
- A handler takes `${query.NAME}` from the parsed `query_params`. The server leaves `raw_query_params` empty
  on a route without parameters to validate.
- `cold_import` prints how many milliseconds it took to import spikard in a new process. It is `null` for
  Rust.
- `protocols` lists what the app serves for the stream workloads: `sse`, `websocket`, `json_rpc`. It may be
  left out.

`examples/reference_app.rs` is an app that reads the workload file when it starts. The tests use it.

## Workloads

`testing_data/bench/workloads.json` is the only definition of the workloads. It lists the routes an app
serves, with what each handler does, and the workloads: the request, the expected response and the
numbers of connections. `testing_data/bench/schema.json` describes the format and the placeholders.

- Before any load, every app is checked with every workload. `verify` compares the responses to three
  requests with the expected ones, and sends the `checks` of the workload, such as a value the route must
  reject. One wrong response stops the whole comparison.
- `LoadGenerator::run` takes a `VerifiedWorkload`, which only `verify` creates, so there is no load without
  it.
- A workload is `validated` if its route has a schema or a typed path parameter, and `raw` otherwise. The
  two are never in one table.

## Load

oha chooses each request at random from up to 10,000 different ones, or as many as fit in 64 MB. Three
limits follow from what oha can do:

- It reports the status of each response and does not look at the body. The harness compares the body of
  one more response after each run.
- It takes different bodies only from the lines of a text file. The multipart and upload workloads send
  the same body for a whole run, and another one in the next run.
- It has one set of headers, so the `middleware` workload sends one token for a whole run.

For each workload and number of connections the four apps take turns. An app is started anew, warmed up
with one run that is not recorded, and measured five times.

CPU time and peak memory come from a cgroup of the app's own. The peak is that since the app was started,
and includes page cache and socket buffers.

## Stream workloads

oha cannot drive event streams, WebSockets or batches of JSON-RPC calls, so the harness has a driver of its own.

```sh
mise run bench:streams -- --workload sse-1000
```

It reads `stream-apps.json`, or `--apps FILE` in the same format, and writes one file for all apps,
`benchmark-results/streams/<run id>/streams.json`. The list may lack a language.

The apps are written by hand: `examples/stream_app.rs` for Rust, and `streams/app.py`, `streams/app.cjs` and
`streams/app.rb` for the bindings. The binding apps run with the packages installed for the generated apps, so
run `mise run bench:apps:build` first. They serve SSE and WebSocket; JSON-RPC is listed as not supported for
them. To run the Rust app only, pass `--apps` a list that has only its entry.

| Workload | Load | Latency |
| --- | --- | --- |
| `sse-100`, `sse-1000`, `sse-10000` | So many streams that begin at once, with 50 events each, one every 100 ms | To the first event |
| `sse-slow-consumer` | 100 streams of 16 KB events. 10 of the clients stop reading for 3 seconds | To the first event |
| `sse-disconnect` | 1,000 endless streams whose clients leave after 5 events | To the first event |
| `websocket-echo-1`, `websocket-echo-64` | So many sockets that send again after each echo | Round trip |
| `websocket-echo-1000-paced` | 1,000 sockets, 10,000 messages per second in all | Round trip, from when the message was due if the last echo came later |
| `json-rpc-64`, `json-rpc-batch-64` | 64 connections with one call, or a batch of 50, in each request | To the whole answer |
| `mcp-tools-list`, `mcp-tools-call` | None. Spikard does not serve MCP, so these are listed as not supported | |

- The driver compares every event, echo and result with the expected one. A missing, repeated, misplaced or
  wrong message makes the run invalid. Before each run it sends the same messages over three connections, and
  a wrong answer there stops the whole command.
- The app runs on a quarter of the logical cores, at least one, and the driver on the others. `taskset` from
  util-linux sets this, and a host with a single core is refused. Two logical cores can be threads of one
  physical core, which the harness does not look at.
- The driver records its own CPU time from when all connections are open. A run in which it used 80% or more
  of what its threads could use is invalid, because the numbers may be those of the driver. That holds for
  any 50 ms of the run, and for the time from the start of all streams to the last of their first events.
- An app is started anew for each run. The memory for each connection is the highest memory of the app during
  the run less that before the first connection, divided by the number of connections. It includes the
  buffers of the sockets.
- The jitter is how far the time between two events was from the interval, whichever side caused it.
- `disconnect_cleanup_ms` is the time from when the clients left until the app counts no open stream.
- A workload an app does not serve is in `not_supported` with the reason, never left out.
- No verdict is given on the ratios between apps, because the noise floor is that of the HTTP workloads.

An app serves these endpoints, the last only if it lists `json_rpc`:

- `GET /streams/sse?stream=S&events=N&interval_ms=M&bytes=B` streams `N` events with the data
  `{"stream": S, "sequence": 0, "text": "xx..."}`. The sequence counts up from 0, the text is `B` times `x`,
  and the app waits `M` milliseconds before each event but the first. Then it ends the stream.
- `GET /streams/sse/open` answers with the number of streams it has not ended, as JSON.
- `/streams/websocket` returns each JSON message unchanged.
- `POST /rpc` has the JSON-RPC method `echo`, which returns its parameters.

`benches/tool_schemas.rs` measures without a network how long it takes to compile the input schema of a large
agent tool, and to check valid and invalid arguments:
`cargo bench --package benchmark-harness --bench tool_schemas`.

## Results

`schema/result.schema.json` describes a result file. `ResultFile::write` checks the file against it first,
and `ResultFile::parse` refuses a `schema_version` it does not know. To change the schema, raise the version
in the schema and `SCHEMA_VERSION`, and add the digest to `tests/harness/results.rs`.

One unexpected or missing response makes a run invalid. Invalid runs stay in the file, but the summary is the median,
minimum and maximum of the valid ones, and there is none for fewer than five.

Version 2 of the schema added `not_supported`, the loads `event_streams` and `calls`, and `stream` in samples
and summaries, which is `null` for the HTTP workloads. For SSE a request is a stream, and for `calls` with a
`batch` it is a whole batch: `message_count` counts its calls.

`bench:overhead` writes the files and then fails if a result has no summary. With `--allow-incomplete` it lists these
results and succeeds, unless an app has no complete result at all.

`overhead` holds the medians of a binding divided by those of the Rust app from the same run.

### Results for publication

`.github/workflows/bench-overhead.yaml` runs on the runner whose label you give it. It builds the apps, measures the
noise floor there, compares the bindings, checks the files as the docs build does, and uploads them as the artifact
`benchmark-results`. It has no schedule and publishes nothing. Use a host that runs nothing else at the time:

```sh
gh workflow run bench-overhead.yaml --field runner=<label of the benchmark host>
```

It passes `--allow-incomplete`, because the Ruby app cannot finish every wait workload, and warns about each result
that is missing. The page shows `no result` for these.

The three comparisons take about four and a half hours with the default duration. GitHub stops a job on its own
runners after six.

## Results page

`page` renders the tables of `docs/benchmarks.md` from the published result files in `testing_data/bench/published/` to
`benchmark-results/page/results.md`, which the page includes. Without result files it renders a sentence that
nothing is published. The README of that directory says what to do before you publish.

It fails, and leaves no output, if:

- a file is invalid, has an unknown `schema_version`, or a median or ratio that does not follow from its samples;
- the files are not the four of one run, or the run has no noise floor or no link to a workflow run;
- a result is of another framework;
- there is a number with a unit, such as a latency or a percentage, or a table with a number in
  `docs/benchmarks*.md`. A line with a `|` counts as a table.

## Noise floor

The noise floor is the largest relative difference between two runs of the same apps (A/A). A difference
that is not larger is a tie. **It has not been measured on a benchmark host yet.** Without it,
`noise_floor` in a result file is `null`, every `verdict` is `null`, and the printed table marks each ratio
with `?`. Do not publish such a ratio as a finding.

To measure it on a host:

1. Run `mise run bench:overhead` twice without changing anything, and again for more pairs.
2. Pass the files of each app from both runs to
   `cargo run --release --package benchmark-harness -- noise-floor <first>/rust.json <second>/rust.json ...`,
   and save what it prints. It refuses results without a summary. With `--allow-incomplete` it leaves out and lists
   those that have none in either file of a pair.
3. Pass that file to the later runs with `--noise-floor FILE`.

It is valid for the host it was measured on. A file with the noise floor of another host is refused, and a new
kernel counts as another host.

## Instruction-count gate

`instructions/gate.py` builds the criterion benches of this checkout and of another one, runs those listed in
`instructions/gate.json` under callgrind, and compares the instructions they execute. It needs valgrind.

```sh
git worktree add --detach /path/to/base origin/main
mise run bench:instructions -- --base /path/to/base
```

- It fails if a bench executes over 5% more instructions, if a listed bench does not run, and if nothing was
  compared. It prints how many benches it compared.
- `route_matching/*` counts only the lookup of a route, in the crate axum uses for it. A lookup is a small part
  of a request, so a lookup that is 10% slower can stay below 5% in `router/*`, which counts whole requests.
  Work that Spikard adds around the lookup shows up only in `router/*`.
- Both sides are built and counted on one machine, so no baseline is stored and a new compiler or processor
  does not look like a regression.
- To accept a regression, give the bench its own `threshold` in `gate.json` in the pull request that causes
  it, and remove it in the next one.

To check that the gate notices a slower lookup, compare a commit with itself plus a `matchit` that repeats
one lookup in ten:

1. Copy the source of the locked `matchit` version out of the cargo registry. In `Router::at` in
   `src/router.rs`, count the calls in a static `AtomicUsize`, and for every tenth call run
   `std::hint::black_box(self.root.at(path.as_bytes()).is_ok())` first.
2. Add `matchit = { path = "<the copy>" }` to `[patch.crates-io]` in `Cargo.toml` of this checkout, and run
   `cargo metadata --offline > /dev/null` to update `Cargo.lock`, because the gate builds with `--locked`.
3. Run the gate with `--base` set to an unchanged worktree of the same commit. It must fail and name
   `route_matching/*`. Without the patch it must pass.

## Binding conversion benches

`bindings/` measures the handler bridge of a binding without a network: a request into the host language and
the response back, for bodies of 1 KB and 100 KB with 5 and 50 headers. The same handler written in Rust is
measured next to it, and the difference is the cost of the bridge.

```sh
mise run bench:binding:python
mise run bench:binding:node -- --smoke   # call everything once
```

- `bindings/conversion` defines the cases, the checks and the criterion loop.
- `bindings/python` and `bindings/node` compile the generated sources of the binding as a library, and export
  its bridge from an extension module. They need the dependencies of the generated crate; the script tests
  compare the two manifests.
- criterion runs inside the host process, because the Node-API exists only there. `packages/python/benches`
  and `crates/spikard-node/benches` hold the handlers and time the same calls from the host.
- Before it is timed, every handler must return the body it was given and the length of the raw body. A debug
  build is refused. A run in which one of the 8 benches of either side is missing fails.

To add Ruby, add an extension crate like the other two, a handler and a host bench in its package, and an
entry in `BINDINGS` in `bindings/run.py`.
