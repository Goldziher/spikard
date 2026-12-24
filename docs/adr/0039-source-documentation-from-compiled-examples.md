---
status: proposed
date: 2026-12-24
decision-makers: ["Project maintainers"]
---

# Source documentation from compiled examples

## Context and Problem Statement

The documentation describes an API that does not exist. The README's Python and TypeScript examples, the quickstarts for Python, TypeScript, Ruby and PHP, the Go README and most rendered snippets call symbols the packages do not export. Eight bindings have 40 snippet files each that no page includes, and their package READMEs say only to see the repository. The feature parity matrix marks features as supported that no binding exports. `docs/llms.txt` describes styles the bindings do not have, lists six of sixteen references and pins a release candidate; the agent skill covers only the code generation commands and contains no handler code. Version pins in prose are stale, the snippet gap check was silenced with thousands of gaps open, and there is no `examples/` directory although the README promises one. An agent reading these files will write code that fails. How is documentation kept true?

## Decision Drivers

- Agents and people copy examples verbatim; an example that does not run is worse than none.
- Hand-typed facts have drifted repeatedly, so facts must be rendered from a source that is checked.
- The work must scale across bindings without a writer per language.

## Considered Options

- Examples are programs in the repository that CI runs; every code block and fact is extracted from them
- Keep hand-written snippets and add a compile check
- Reduce the docs to generated API reference

## Decision Outcome

Chosen option: "Examples are programs in the repository that CI runs; every code block and fact is extracted from them", because a snippet that is a region of a tested program cannot reference a missing symbol.

- **Examples directory.** `examples/<language>/<topic>/` holds small runnable applications for every Tier 1 and Tier 2 binding and for Rust: hello world, validation, auth, hooks, dependency injection, SSE, WebSocket, error handling, testing, an OpenAPI-generated project, and an agent tool server (ADR 0031). Tier 2 covers its core set. Each has a test that starts it and makes a request.
- **Snippets are regions.** Every code block on the docs site, in the root README and in the package READMEs is a marked region of an example file, extracted at build time. Shell commands and program output are exempt but are produced by running the example in CI where they show output. Extraction and validation use alef's snippet system, extended upstream if needed, not a bespoke checker. The docs build fails on a code block that is not sourced this way, and on a snippet file that no page includes. The 320 orphan snippet files and the fictional ones are removed.
- **Facts are variables.** The version, package coordinates, tier, supported platforms and runtime versions are rendered from the same tables the release workflow uses (ADR 0036). No version is typed in prose.
- **Generated matrices.** The support matrix comes from exports and test results (ADR 0026, 0034).
- **Agent files.** `llms.txt` is generated from the docs navigation; `llms-full.txt` contains the guides and one complete example per Tier 1 language. The agent skill is split into a user skill (how to build a service with spikard, with handler code extracted from the examples, per language) and contributor guidance, which stays in `AGENTS.md`. An error reference lists every problem `code` with cause and fix (ADR 0029). The development MCP server serves these pages (ADR 0033).
- **Positioning.** The README states in its first screen what spikard is, who it is for, its tiers and maturity, shows one spec-to-running-service example with the command and the output, and links a comparison page whose numbers come only from the benchmark suite (ADR 0035).
- **Roadmap and features.** `docs/features.md` lists only what the support matrix shows; `docs/roadmap.md` separates shipped, in progress and planned, and follows ADR 0025.

The project's documentation rules in `AGENTS.md` are updated to describe this pipeline, including the task names contributors run.

### Consequences

- Good, because a breaking API change fails the docs build until examples are updated.
- Good, because agents get one accurate, complete file to read.
- Good, because examples double as the bodies of the per-language snippet good-first-issues.
- Bad, because the current docs shrink sharply before examples exist for each topic.
- Bad, because the docs build now needs every Tier 1 and Tier 2 toolchain, so it runs as part of the bindings CI rather than standalone.

### Confirmation

The docs build runs in required CI and fails on an unsourced code block, an orphan snippet or a typed version. A negative control, renaming an exported symbol in a scratch branch, must fail the example tests and therefore the docs build. An agent evaluation, run before each release candidate, gives a model only `llms-full.txt` and a task per Tier 1 language and reports how many produced services pass the matching example test; it is advisory and its result is published with the release notes.

## Pros and Cons of the Options

### Examples are programs in the repository that CI runs; every code block and fact is extracted from them

- Good, because truth is enforced by the build.
- Bad, because writing docs now means writing a tested example first.

### Keep hand-written snippets and add a compile check

- Good, because existing files are kept.
- Bad, because most of them would fail the check, and a fragment that compiles in isolation still may not run.

### Reduce the docs to generated API reference

- Good, because it is always accurate.
- Bad, because a reference does not teach how to build a service, which is what agents and newcomers need.

## More Information

- ADR 0025, ADR 0026, ADR 0029, ADR 0031, ADR 0033, ADR 0035, ADR 0036.
- Tracking epic: [#374](https://github.com/Goldziher/spikard/issues/374).
