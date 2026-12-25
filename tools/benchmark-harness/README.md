# Benchmark harness

Runs the HTTP workloads in `testing_data/bench/workloads.json` against the Spikard benchmark apps, and
compares the apps of the Tier 1 bindings with the Rust app. ADR 0035 describes what it is for. The crate is
not published. It runs on Linux.

```sh
mise run bench:overhead                                         # every workload, all four apps
mise run bench:overhead -- --workload plain-text --duration 5
mise run bench:profile -- --lang python --workload json-echo-1kb
mise run bench:test                                             # the tests of the harness
```

`bench:overhead` writes a result file for each app to `benchmark-results/overhead/<run id>/` and prints the
ratios. It takes about an hour and a half with the default settings.

## Requirements

- The generated apps, built, and the file that lists them (`e2e/bench/apps.json`, or `--apps FILE`).
- [oha](https://github.com/hatoo/oha) in `PATH`, or `--oha FILE`. The harness was written for version 1.17.
- cgroup v2 with Linux 5.19 or later, and systemd. The tasks start the harness with
  `systemd-run --user --scope --property=Delegate=yes`, because it needs a cgroup it may divide.
- For profiles: `perf` for Rust and TypeScript, `py-spy` for Python, `rbspy` for Ruby, and the permission to
  attach to a process (`kernel.perf_event_paranoid`, `kernel.yama.ptrace_scope`). A Rust app or binding
  that was stripped has no function names in the flamegraph.

## Apps

The harness runs exactly four apps: Rust, Python, TypeScript and Ruby. The generator of the apps lists them:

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
- All apps must have the same number of `workers`.
- A handler takes `${query.NAME}` from the parsed `query_params`. The server leaves `raw_query_params` empty
  on a route without parameters to validate.
- `cold_import` prints how many milliseconds it took to import spikard in a new process. It is `null` for
  Rust.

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

## Results

`schema/result.schema.json` describes a result file. `ResultFile::write` checks the file against it first,
and `ResultFile::parse` refuses a `schema_version` it does not know. To change the schema, raise the version
in the schema and `SCHEMA_VERSION`, and add the digest to `tests/harness/results.rs`.

One unexpected or missing response makes a run invalid. Invalid runs stay in the file, but the summary is the median,
minimum and maximum of the valid ones, and there is none for fewer than five.

`overhead` holds the medians of a binding divided by those of the Rust app from the same run.

## Noise floor

The noise floor is the largest relative difference between two runs of the same apps (A/A). A difference
that is not larger is a tie. **It has not been measured on a benchmark host yet.** Without it,
`noise_floor` in a result file is `null`, every `verdict` is `null`, and the printed table marks each ratio
with `?`. Do not publish such a ratio as a finding.

To measure it on a host:

1. Run `mise run bench:overhead` twice without changing anything, and again for more pairs.
2. Pass the files of each app from both runs to
   `cargo run --release --package benchmark-harness -- noise-floor <first>/rust.json <second>/rust.json ...`,
   and save what it prints.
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
