---
status: accepted
date: 2026-12-24
decision-makers: ["Project maintainers"]
supersedes: "0007"
---

# Scope observability for v1.0.0

## Context and Problem Statement

ADR 0007 is accepted and describes OpenTelemetry integration, and `docs/features.md` lists observability. In the code, `tracing` appears in five files, the only spans are in dependency injection, there is no request span, no metrics and no OpenTelemetry wiring, `TraceLayer` is off by default and innermost, health checks are documented but absent, and a few `eprintln!` calls remain in library code. ADR 0021 plans a telemetry subsystem for the deferred service toolbox. What does the 1.0 runtime emit, and what does it leave to the application?

## Decision Drivers

- With error detail removed from responses (ADR 0029), the request span is the only place a failure can be diagnosed.
- A library emits and never installs a global subscriber or exporter.
- Bindings need a way to see the same signals without a Rust toolchain.

## Considered Options

- Emit spans and metrics from the core; optional OpenTelemetry export behind a feature and a config switch
- Full OpenTelemetry SDK always on
- Leave observability to tower layers the user adds

## Decision Outcome

Chosen option: "Emit spans and metrics from the core; optional OpenTelemetry export behind a feature and a config switch", because the core must be diagnosable by default while exporters stay a deployment choice.

- **Spans.** One span per request, opened after the request ID is assigned (ADR 0028), named by method and route template, with fields following the OpenTelemetry HTTP semantic conventions. Child spans for validation, dependency resolution, hooks and the handler call. Stream and WebSocket connections get a connection span. Field names are a documented, stable set.
- **Events.** Failures are recorded on the request span with the problem `code`, the internal detail and, for binding handlers, the host exception type. Nothing sensitive is recorded: header and cookie values are redacted by an allowlist.
- **Metrics.** Emitted through the `metrics` crate facade, which records nothing until the application installs a recorder: request count, duration histogram, in-flight requests, body sizes, rate-limit rejections and active streams, by route template and status class.
- **Propagation.** W3C trace context is extracted from requests and available to handlers in every Tier 1 binding.
- **Export.** The crates only emit. A `telemetry` option in `ServerConfig`, backed by an `otel` Cargo feature that is on in the prebuilt binding artifacts, installs an OTLP exporter for traces and metrics when the application asks for it; this export path is a preview at 1.0 while the span and metric names are stable; Rust users may instead install their own subscriber. A binding can also register a log sink to receive events in the host's logging system.
- **Health.** Optional liveness and readiness endpoints, off by default, listed in the public-route allowlist when enabled.
- **Hygiene.** The workspace denies the print lints; `tracing` is the only logging surface in library crates.

The toolbox telemetry subsystem in ADR 0021 remains deferred and will build on these signals. This record supersedes ADR 0007 when accepted.

### Consequences

- Good, because a 500 with a request ID can be traced to its cause.
- Good, because binding users get traces and metrics through configuration alone.
- Bad, because the `otel` feature adds dependencies and size to prebuilt artifacts.
- Bad, because span and metric names become part of the stable surface and must follow semantic-convention changes carefully.

### Confirmation

A test installs a capturing subscriber, sends requests through each pipeline stage and asserts the span tree and field names against a snapshot. A metrics test asserts the counters after a known request sequence. A fixture asserts trace context reaches a handler in each Tier 1 binding. Clippy's `print_stdout`, `print_stderr` and `dbg_macro` are set to deny in the workspace lints.

## Pros and Cons of the Options

### Emit spans and metrics from the core; optional OpenTelemetry export behind a feature and a config switch

- Good, because it follows the emit-not-install rule and still serves bindings.
- Bad, because two ways to export must be documented.

### Full OpenTelemetry SDK always on

- Good, because one path.
- Bad, because a library would install global state and force dependencies on every user.

### Leave observability to tower layers the user adds

- Good, because no code to own.
- Bad, because binding users cannot add tower layers.

## More Information

- ADR 0007 (to be superseded), ADR 0021 (deferred), ADR 0028, ADR 0029.
- [OpenTelemetry HTTP semantic conventions](https://opentelemetry.io/docs/specs/semconv/http/http-spans/).
- Tracking epic: [#149](https://github.com/Goldziher/spikard/issues/149).
