---
type: Decision
title: ADR Discipline
x-ai-rulez:
  kind: rule
  id: adr-discipline
  metadata:
    priority: high
---

- Record a lasting choice between real alternatives (dependency, architecture, public API, build, release or tooling policy) as an ADR with `adrlint new`. This repository's log is `docs/adr/` (`.adrlint.toml`), so the docs site publishes it; org-wide decisions go in `agent-conventions/adrs/`, which repo ADRs cite instead of restating.
- ADR 0025 to 0039 are accepted and hold the v1.0.0 design. Follow them in new work. Not all of it has shipped: check the code before you describe a decision as current behaviour.
- Never edit an accepted ADR. Add one that amends it (`amends: ["NNNN"]`) or supersedes it (`supersedes: "NNNN"`; `adrlint unlock <old> --reason`, set the old one's `status: superseded` and `superseded-by: "NNNN"`, `adrlint lock`). The shared ADR authoring skill covers shape, index and seeds.
