# Benchmark harness

Runs the HTTP workloads in `testing_data/bench/workloads.json` against a benchmark app and writes the
results under a versioned schema. ADR 0035 describes what it is for. The crate is not published.

The load generator is not part of the crate yet. It implements `run::LoadGenerator`.

## Workloads

`testing_data/bench/workloads.json` is the only definition of the workloads. It lists the routes an app
serves, with what each handler does, and the workloads: the request, the expected response and the
numbers of connections. `testing_data/bench/schema.json` describes the format and the placeholders.

- Every request differs in its target or its body, so a cache cannot answer it.
- `verify` compares the responses to three requests with the expected ones, and sends the `checks` of the
  workload, such as a value the route must reject. `LoadGenerator::run` takes a `VerifiedWorkload`, which
  only `verify` creates, so there is no load without it.
- A workload is `validated` if its route has a schema or a typed path parameter, and `raw` otherwise.
  `ResultFile::tables` keeps the two apart.

## Results

`schema/result.schema.json` describes a result file. `ResultFile::write` checks the file against it first,
and `ResultFile::parse` refuses a `schema_version` it does not know. To change the schema, raise the version
in the schema and `SCHEMA_VERSION`, and add the digest to `tests/harness/results.rs`.

One unexpected response makes a run invalid. Invalid runs stay in the file, but the summary is the median,
minimum and maximum of the valid ones, and there is none for fewer than five.

## Noise floor

The noise floor is the largest relative difference between two sets of runs of the same app (A/A). A
difference that is not larger is reported as a tie. **It has not been measured on a benchmark host yet**, so
`noise_floor` in a result file is `null` and nothing may be compared.

To measure it on a host:

1. Run every workload against the Rust app at least five times, and again without changing anything.
2. Repeat this, with a restart of the app in between, to get several pairs for each workload.
3. Pass the pairs of summaries to `NoiseFloor::measure`, and put the result in the later result files.

It is valid for the host it was measured on. A file with the noise floor of another host is refused, and a new
kernel counts as another host.
