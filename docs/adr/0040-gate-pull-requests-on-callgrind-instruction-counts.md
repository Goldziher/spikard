---
status: proposed
date: 2026-12-25
decision-makers: ["Project maintainers"]
amends: ["0035"]
---

# Gate pull requests on callgrind instruction counts

## Context and Problem Statement

ADR 0035 requires a regression gate on pull requests that counts instructions, because wall-clock times on shared runners are too noisy. It does not name the tool, the threshold or the benches. Which tool counts, what is a count compared with, and when does the check fail?

## Decision Drivers

- The gated benches must be the criterion benches the project already has, not a second set.
- A pull request from a fork must get the same check, without access to a secret.
- Route matching that is 10% slower must fail (issue #412), although the lookup is a small part of a request.
- A new compiler, C library or runner processor must not look like a regression.
- A gate that compared nothing must fail.

## Considered Options

- Callgrind run directly on the criterion benches, with the base commit built and counted in the same job
- iai-callgrind, now published as gungraun, with a baseline stored for each commit on `main`
- CodSpeed

## Decision Outcome

Chosen option: "Callgrind run directly on the criterion benches, with the base commit built and counted in the same job", because it reuses the bench definitions, stores nothing, and needs no service and no dependency beyond valgrind.

- **Tool:** `tools/benchmark-harness/instructions/gate.py`, run by `mise run bench:instructions`. The benches make their inputs first and then run 256 calls inside one function. Callgrind counts only that function.
- **Comparison:** the median of three counts for each bench, against the first parent of the merge commit.
- **Threshold:** 5% more instructions fail the check. A pull request that accepts a regression raises the threshold of that bench in `gate.json`, where the reviewer sees it.
- **Route matching:** `route_matching/*` counts only the lookup in `matchit`, the crate axum finds routes with, on the routes of the `router` benches. Its threshold is also 5%, so a lookup that is 10% slower fails. `router/*` counts whole requests and covers the work Spikard adds around the lookup.
- **Allocations:** the budget in `crates/spikard-http/tests/allocation_budget.json` is a separate hard gate without a tolerance. `mise run bench:allocations` checks it with the release profile of `Cargo.toml`, because the optimizer can remove an allocation. `mise run rust:test` includes it on x86_64 Linux.
- **No comparison, no pass:** a listed bench that does not run, a count of zero, and an empty comparison each fail. The report states how many benches were compared.

### Gated benches

| Group | Benches |
| --- | --- |
| `route_matching` | `static/100`, `1_param/100`, `3_params/100`, `not_found/100` |
| `router` | `static/100`, `1_param/100`, `1_param/1000`, `3_params/100`, `not_found/100` |
| `extract` | `headers/20`, `cookies/5`, `query/15` |
| `parse` | `urlencoded_10_fields/form_route`, `multipart_1kb/form_route` |
| `serialize` | `request_data/1kb`, `response/1kb`, `problem_details/1_error` |
| `stack` | `no_middleware`, `request_id`, `compression`, `timeout`, `jwt_auth`, `rate_limit`, `hooks_not_registered`, `hooks_registered` |
| `validate` | `valid/1kb`, `invalid/1kb`, `parameters/valid`, `compile/body_schema` |

`gate.json` is the list in effect. Adding a bench needs no new decision; removing one or raising the common threshold does.

### Consequences

- Good, because the failure names the bench and both counts, and can be reproduced on any Linux machine with valgrind.
- Good, because the job needs no secret.
- Bad, because the job builds the benches twice.
- Bad, because instruction counts miss cache misses, lock contention and system calls. `bench:micro` and `bench:overhead` measure time.
- Bad, because most benches count a whole request, so a slowdown of a small part of it can stay below the threshold. `route_matching` counts the lookup alone for that reason.
- Bad, because `route_matching` calls `matchit` directly. If axum changes its lookup, the bench has to follow. A script test fails when the build has two versions of `matchit`, or axum no longer uses it.

### Confirmation

The check becomes required on `main` after a week without a false failure. Before that, a pull request that makes the route lookup 10% slower must fail it and name a `route_matching` bench, and ten runs of a pull request that changes nothing must pass.

## Pros and Cons of the Options

### Callgrind run directly on the criterion benches, with the base commit built and counted in the same job

- Good, because the timed and the counted benches are the same code.
- Bad, because the comparison script is ours to maintain.

### iai-callgrind, now published as gungraun, with a baseline stored for each commit on `main`

- Good, because it is maintained by others.
- Bad, because it has its own bench macros, so every bench would be written twice.
- Bad, because a stored baseline is out of date whenever the compiler or the runner image changes.

### CodSpeed

- Good, because it runs criterion benches through a compatibility layer and shows a history.
- Bad, because results go to an external service, which becomes part of a required check.

## More Information

- ADR 0035.
- Issue: [#412](https://github.com/Goldziher/spikard/issues/412).
