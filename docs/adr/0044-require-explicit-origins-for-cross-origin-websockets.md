---
status: proposed
date: 2026-12-30
decision-makers: ["Project maintainers"]
amends: ["0030"]
---

# Require explicit origins for cross-origin WebSockets

## Context and Problem Statement

ADR 0030 says that the `Origin` of a WebSocket handshake is checked against the CORS policy. A route without `allowed_origins` therefore takes over a CORS policy of `*` and accepts every page. The two protocols treat credentials differently: a CORS response with the origin `*` cannot be read with cookies, but a browser sends the cookies with every WebSocket handshake. An application that opens its HTTP API to every origin may not intend the same for its sockets. Does a wildcard CORS policy open the WebSocket routes?

## Decision Drivers

- A page of another origin must not open a socket with the cookies of the user unless the application says so.
- An application that lists its frontends in the CORS policy should not have to list them twice.
- The default must be settled before 1.0.0.

## Considered Options

- Do not take over a wildcard: without `allowed_origins`, a CORS policy of `*` means the same origin only
- Take over the wildcard, as today
- Never take over the CORS policy

## Decision Outcome

Chosen option: "Do not take over a wildcard", because it closes the gap without repeating the list of a policy that names its origins.

The rule of a route:

| `allowed_origins` | CORS policy of the route | Accepted `Origin` |
| --- | --- | --- |
| Listed | any | The listed origins |
| `*` | any | Every origin |
| Not set | Listed origins | The origins of the policy |
| Not set | `*`, alone or among other entries | The origin of the server |
| Not set | None | The origin of the server |

A handshake without an `Origin` header is accepted under every rule, as before. A CORS policy that combines `*` with credentials is still an error at startup.

### Consequences

- Good, because opening an HTTP API does not open the sockets.
- Bad, because an application that relied on the wildcard has to set `allowed_origins: ["*"]` on the WebSocket settings.

### Confirmation

Tests in `crates/spikard-http/tests/websocket_limits.rs` cover every combination of `allowed_origins` and CORS policy with a handshake of the same origin, of another origin and without an `Origin` header.

## Pros and Cons of the Options

### Do not take over a wildcard

- Good, because the permissive WebSocket setting is always written on a WebSocket route or setting.
- Bad, because a wildcard now means something else for HTTP and for WebSocket.

### Take over the wildcard, as today

- Good, because one policy describes both.
- Bad, because a public API with cookie sessions on its sockets is open to every page.

### Never take over the CORS policy

- Good, because the two settings are independent.
- Bad, because every application with a frontend on another origin has to list it twice.

## More Information

- ADR 0030, ADR 0037.
- [Issue #482](https://github.com/Goldziher/spikard/issues/482).
