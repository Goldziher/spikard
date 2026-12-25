---
status: accepted
date: 2026-12-25
decision-makers: ["Project maintainers"]
amends: ["0032"]
---

# Keep SQL to HTTP as schema extraction

## Context and Problem Statement

`spikard generate sql` reads annotated SQL queries through scythe and writes JSON files: `handlers.json` with route metadata, `openapi.json` with an OpenAPI 3.1 document, and `spikard-sql.json`, a sidecar that describes one query function per route and language. ADR 0032 makes the command a preview and leaves its scope open: it "either gains handler generation or is described as schema extraction only". No Spikard generator or package reads `handlers.json` or the sidecar, and the documentation promised handlers that the command never wrote. Does the command generate handlers at 1.0?

## Decision Drivers

- The guaranteed matrix of ADR 0032 does not include SQL, so work on it must not delay the matrix.
- The path from a specification to handler code should exist once.
- scythe owns the query functions. Spikard owns the HTTP vocabulary.
- The help and the documentation must describe what the command writes.

## Considered Options

- Schema extraction only, with handler skeletons from the OpenAPI front end
- A SQL front end that fills the shared representation
- A separate handler emitter driven by the sidecar

## Decision Outcome

Chosen option: "Schema extraction only, with handler skeletons from the OpenAPI front end", because `spikard generate openapi` already turns `openapi.json` into routes, models and handler skeletons, so that a second path would add only the call to the query function.

- `spikard generate sql` writes JSON and no source code. It stays a preview outside the stability policy of ADR 0027.
- `openapi.json` is the interface to the rest of the code generation. It carries no `x-*` extensions.
- `handlers.json` and `spikard-sql.json` are output for the tools of the user. Any release may change or remove them.
- Spikard generates no database access. scythe generates the query functions, and the user calls them from the handlers. The function and module names in the sidecar follow naming rules in Spikard. They are not read from the output of scythe.
- The help, the MCP tool and the documentation call the command a preview and say that it writes no handlers.

If handler generation is wanted after 1.0, a new record decides it. It must be a front end in `spikard-codegen` that fills the shared representation of ADR 0032, next to the OpenAPI front end, with a reference from an operation to the function that implements it. The language back ends then render the call. It must not be an emitter of its own in `spikard-cli`, and it must take the names of the query functions from scythe.

### Consequences

- Good, because one front end and one set of back ends produce every handler skeleton.
- Good, because the escaping, the file split and the regeneration contract of ADR 0032 apply to the skeletons without more work.
- Bad, because the user writes the call from each handler to its query function.
- Bad, because the command writes two files that nothing in Spikard reads.

### Confirmation

A test passes the `openapi.json` of `generate sql` to `generate openapi` for each guaranteed language and checks the route in the result. A second test checks that `spikard generate sql --help` starts with the word "Preview" and names the three files.

## Pros and Cons of the Options

### Schema extraction only, with handler skeletons from the OpenAPI front end

- Good, because it needs no new generator.
- Bad, because it takes two commands.

### A SQL front end that fills the shared representation

- Good, because a handler could call its query function without user code.
- Bad, because the shared representation needs a notion of an implementing function that no other input has.
- Bad, because Spikard would depend on the names and signatures that scythe generates in each language.

### A separate handler emitter driven by the sidecar

- Good, because the sidecar already has the shape for it.
- Bad, because it repeats the per-language string building that ADR 0032 removes.

## More Information

- ADR 0027, ADR 0032 (scope of the SQL path amended).
- [SQL-to-HTTP guide](../guides/sql-codegen.md).
- [scythe](https://github.com/Goldziher/scythe).
- Decided in [#338](https://github.com/Goldziher/spikard/issues/338). Tracking epic: [#320](https://github.com/Goldziher/spikard/issues/320).
