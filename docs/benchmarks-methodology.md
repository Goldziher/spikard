# Benchmark methodology

The harness in [`tools/benchmark-harness`](https://github.com/Goldziher/spikard/tree/main/tools/benchmark-harness)
measures the overhead of the Python, TypeScript and Ruby bindings against the Rust core. This page describes how it
gets the numbers on the [results page](benchmarks.md) and what they do not show.

## Apps

There is one app for Rust and one for each of the three bindings. They are generated from the same workload file, so
they have the same routes, schemas and answers, and each handler is written as a user of that language would write
it. Every app is one server process with the default runtime settings of its binding.

The Rust code of all four apps is built with the same compiler optimizations, those of `[profile.release]` in the
root `Cargo.toml`: fat LTO, one codegen unit and stripped symbols. The Python and TypeScript packages are published
with that profile too. The Ruby gem is not, so it can be slower or larger than the results show. The size of the
difference has not been measured. The Ruby binding also has its own lock file, so the versions of its Rust
dependencies can differ from those of the other apps.

## Release profile of the published packages

The native crates of the Ruby, PHP, Elixir and Dart packages are outside the Cargo workspace. The Ruby crate, for
one, is also built where the workspace does not exist, on the machine that installs the source gem; the PHP crate is
left out so that a build of the whole workspace does not need `libphp`. Cargo reads profiles from the workspace root
only, so these four crates are published with the default release profile of Cargo: no fat LTO, more than one codegen
unit and symbols that are not stripped.

The difference remains because alef generates the four manifests and has no setting for a Cargo profile, and it
overwrites an edit made by hand.

## Workloads

[`testing_data/bench/workloads.json`](https://github.com/Goldziher/spikard/blob/main/testing_data/bench/workloads.json)
defines the requests and the expected responses: plain text, JSON of two sizes, path and query parameters, bodies
that are checked against a schema, forms, uploads, a route with middleware, and handlers that wait.

A workload is *validated* if the server checks its input against a schema or a typed path parameter, and *raw* if it
does not. The two are in separate tables, because a validated request does more work.

Before any load, the harness compares the responses of every app with the expected ones. If one is wrong, no app is
measured.

## Load

[oha](https://github.com/hatoo/oha) sends the requests from the same host. The load is closed-loop: each connection
sends its next request when it has the response to the last one. A slow app therefore gets fewer requests, and its
latency percentiles leave out the time that a request would have waited in a queue. Do not read them as the latency
at a fixed rate of requests.

The apps take turns for each workload and number of connections, so that a change of the host affects them alike.
An app is started anew for each, and warmed up with a run that is not recorded.

## Runs

- One wrong or missing response makes a run invalid. The tables say how many runs were valid.
- A result is the median of the valid runs. With fewer than five there is none, and the table says so.
- CPU time and peak memory are those of the control group of the app. The peak counts from the start of the app and
  includes page cache and socket buffers.

## Ratios and ties

A ratio is the median of a binding divided by that of the Rust app from the same run.

The noise floor is the largest difference between two runs of unchanged apps on the same host. A difference that is
not larger is shown as a tie. Results from a host without a measured noise floor are not published.

## What the results do not show

- The load generator shares the host with the app, so the absolute values are lower than those of a server that has
  a host to itself. Compare the ratios.
- The workloads are small and do no database or file access. In a service, the time spent in your own code often
  matters more than the overhead of the binding.
- The Python app declares the query parameters it reads, also on raw routes. The other apps do not.
- The Ruby binding runs one handler at a time, so a handler that waits holds up all other requests.

## Where the numbers come from

The tables are generated from result files that follow a
[versioned schema](https://github.com/Goldziher/spikard/blob/main/tools/benchmark-harness/schema/result.schema.json).
The build of the page fails if a file is invalid, has an unknown schema version, or has no link to the workflow run
that produced it. It also fails if the text has a number with a unit, or a table with a number,
because a result must not be typed by hand.
