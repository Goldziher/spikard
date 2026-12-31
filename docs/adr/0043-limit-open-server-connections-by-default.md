---
status: proposed
date: 2026-12-30
decision-makers: ["Project maintainers"]
amends: ["0030"]
---

# Limit open server connections by default

## Context and Problem Statement

ADR 0030 gives every protection that needs no knowledge from the user a default, but no value for the number of connections that the whole server holds open. `ServerConfig::max_connections` exists and is off unless the application sets it, so a client can open connections until the process runs out of memory or file descriptors. What is the default?

## Decision Drivers

- A server built from the default configuration must have a bound on what idle and slow clients can hold.
- The bound must not refuse the traffic of an ordinary application.
- A WebSocket or SSE connection stays in the count of the server for as long as it is open, and each such route already allows 10,000 by default.
- The defaults freeze at 1.0.0.

## Considered Options

- A default of 20,000 connections
- A default of 10,000 connections, the value of a WebSocket or SSE route
- No default limit
- A default that follows the file descriptor limit of the process

## Decision Outcome

Chosen option: "A default of 20,000 connections", because it bounds the server and leaves room beside one WebSocket or SSE route that is full, for HTTP requests and health probes.

`max_connections` that is not set is 20,000, and `0` turns the limit off. Behaviour at the limit does not change: the server accepts no further connection until one closes, so a new client waits in the listen backlog of the operating system.

### Consequences

- Good, because memory for connections has a bound without any setting.
- Good, because one route at its own limit of 10,000 does not stop the rest of the server.
- Bad, because an application that holds more than 20,000 connections must raise the setting.
- Bad, because the limit does not replace the file descriptor limit: a process with a lower one reaches that one first.

### Confirmation

A unit test in `crates/spikard-http/src/config/resolve.rs` checks the default and the value that turns it off. Tests in `crates/spikard-http/tests/timeouts.rs` open one connection more than a limit and check that it waits until another closes, and that `0` removes the limit.

## Pros and Cons of the Options

### A default of 20,000 connections

- Good, because it is twice the limit of one streaming route.
- Bad, because the number is a judgement, not a measurement.

### A default of 10,000 connections, the value of a WebSocket or SSE route

- Good, because there is one number to remember.
- Bad, because one full streaming route would make health probes wait, and an orchestrator would restart a working server.

### No default limit

- Good, because nothing changes for existing users.
- Bad, because the safe setting needs knowledge that ADR 0030 does not assume.

### A default that follows the file descriptor limit of the process

- Good, because it matches what the system allows.
- Bad, because the same application would behave differently on each host, and the limit is commonly 1024, which is too low for many of them.

## More Information

- ADR 0030.
- [Issue #481](https://github.com/Goldziher/spikard/issues/481).
