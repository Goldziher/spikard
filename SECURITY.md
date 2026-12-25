# Security Policy

Spikard is experimental and pre-1.0. It is not yet recommended for production.

## Supported Versions

Before 1.0.0, only the newest 0.x minor version gets security fixes. A fix is released as a new patch version. It is not
copied to older minor versions, so you may have to upgrade to get it.

| Version | Security fixes |
| --- | --- |
| Latest 0.x minor | Yes |
| Older 0.x minors | No |

From 1.0.0, this table applies instead:

| Version | Security fixes |
| --- | --- |
| Latest 1.x minor | Yes |
| Previous 1.x minor | Yes, for six months after the next minor release |
| Older 1.x minors | No |
| 0.x | No |

The table covers the Rust crates, the command-line tool and every binding package, whatever its
[tier](https://goldziher.github.io/spikard/concepts/versioning/#binding-tiers).

## Reporting a Vulnerability

Do not open a public issue, pull request or discussion for a security vulnerability. Use GitHub's
[private vulnerability reporting](https://github.com/Goldziher/spikard/security/advisories/new)
to contact the maintainers privately.

Include:

- the affected package and version, and your platform
- the steps or a small program that reproduce the problem
- the impact: what an attacker can do, and what access they need
- any fix that you suggest
- the name to credit, if you want credit

If you cannot use that form, open a public issue that only asks for a private contact. Do not describe the problem
there.

## Response Targets

The project has few maintainers. These are targets, not guarantees. All times count from the day of your report.

| Step | Target |
| --- | --- |
| Acknowledge the report | 5 working days |
| Say whether we accept it, with a severity | 10 working days |
| Update you while the report is open | Every 14 days |
| Release a fix, critical or high severity | 30 days |
| Release a fix, medium or low severity | 90 days |

We rate severity with [CVSS](https://www.first.org/cvss/). If we miss a target, ask for an update in the advisory.

## Disclosure

We follow coordinated disclosure:

1. You report the problem privately, and we discuss it in a draft GitHub security advisory.
2. We confirm the problem and find the affected versions. If we do not accept the report, we tell you why.
3. We prepare a fix with a test that reproduces the problem. You can review it in the draft advisory.
4. We agree on a disclosure date with you. It is normally the day of the fixed release, and at most 90 days after the
   report unless we agree on another date. If the problem is already public or used in attacks, we publish sooner.
5. We release the fix, and then publish the advisory.

Please keep the details private until the advisory is public.

## Advisories and CVEs

We publish each confirmed vulnerability in a released version as a
[GitHub security advisory](https://github.com/Goldziher/spikard/security/advisories). It names the affected and fixed
versions, the severity, any workaround, and the reporter if they want credit. We request a CVE identifier through
GitHub when we prepare the advisory. The [changelog](CHANGELOG.md) entry of the fixed release links the advisory.

## Scope

In scope:

- the Rust crates, the binding packages, the command-line tool and its MCP server in this repository
- the code that the Spikard generators write

Out of scope:

- versions that the table above does not support
- vulnerabilities in a dependency that Spikard does not make reachable; report them to that project
- test applications, benchmarks and example programs in this repository
- floods of ordinary traffic
- attacks that need control of the server's machine, configuration or source code
- scanner output without a way to reproduce the problem
- the absence of TLS in the server, which is
  [by design](https://github.com/Goldziher/spikard/blob/main/docs/adr/0030-ship-secure-defaults-and-reject-unsafe-configuration.md)

If you are not sure whether something is in scope, report it privately.
