---
type: Decision
title: Issue Conventions
x-ai-rulez:
  kind: rule
  id: issue-conventions
  metadata:
    priority: high
---

# Issue Conventions

Every GitHub issue, epics included, has a conventional-commit title and a matching label set. Check both before filing or retitling.

## Title

`type(scope): imperative summary`, lower-case first word, no trailing period, 72 characters at most. The scope is optional only for `docs`, `ci` and `chore`.

- Types: `feat`, `fix`, `refactor`, `perf`, `docs`, `test`, `ci`, `chore`. A benchmark is `test(bench)`; `perf` is a measured speed-up.
- Scopes: `core`, `bindings`, one binding (`python`, `node`, `ruby`, `php`, `elixir`, `go`, `java`, `kotlin`, `csharp`, `swift`, `dart`, `zig`, `wasm`, `ffi`), `codegen`, `cli`, `mcp`, `agent`, `security`, `e2e`, `bench`, `release`, `services`, `adr`, `rules`.
- Use a binding scope when one binding is affected, `bindings` when several are.
- The pull request that closes the issue reuses its type and scope.

## Labels

- Exactly one type label, the title's type: `type: feat`, `type: fix`, `type: refactor`, `type: perf`, `type: docs`, `type: test`, `type: ci`, `type: chore`.
- Exactly one priority: `priority: p0` (blocks the milestone), `priority: p1` (should land), `priority: p2` (may slip).
- At least one `area: *` label; the title's scope decides the first one.
- A language label for each binding affected: `rust`, `python`, `typescript`, `ruby`, `php`, `elixir`, `go`, `java`, `kotlin`, `csharp`, `swift`, `dart`, `zig`, `wasm`, `c-ffi`.
- Flags as they apply: `breaking-change`, `api-stability`, `needs-adr`, `post-1.0`, `good first issue`, `help wanted`.
- Create no label outside this set without updating this rule. `dependencies`, `github_actions`, `javascript` and `python:uv` belong to Dependabot.

## Epics and milestones

- An epic carries the `epic` label and its children are linked as sub-issues, never as a task list in the body. Every epic is a sub-issue of the release-tracking epic.
- Every issue has a milestone: `v1.0.0`, or `post-1.0` together with the `post-1.0` label.
- The body has four sections: Problem, Proposed change, Acceptance criteria, References. Cite the ADR that decides the design.

## Security findings

An unpatched vulnerability is a private draft security advisory plus a public issue titled `fix(security): resolve security advisory GHSA-…` that links it. No public issue, ADR or commit describes the defect.
