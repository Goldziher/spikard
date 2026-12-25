# TypeScript examples

> [!WARNING]
> `auth` does not work with the current source: the `App` of the package has no authentication options yet, so do not use
> that program. The types of the package also reject `app.get(path, handler)`, so `mise run examples:typescript` fails at
> the type check.

Small applications that use the public API of the `@spikard/node` package. Each directory holds the program (`app.ts`),
its tests (`app.test.ts`) and a README with the command to run it and the expected output.

| Topic | Shows |
| --- | --- |
| [hello-world](hello-world/) | A route that returns JSON |
| [validation](validation/) | A request body checked against a zod schema |
| [auth](auth/) | JWT, role and API key checks per route. Do not use it yet: the package has no authentication options |
| [error-handling](error-handling/) | RFC 9457 problem details |
| [testing](testing/) | A handler test and a test over a socket |

Node.js runs the TypeScript files directly, which needs Node.js 22.18 or later. Test all of them with
`mise run examples:typescript`. The task also builds the package, which the commands in each README need once, and
type-checks the examples against the types of the package.

## Not covered yet

| Topic | Why | Tracking issue |
| --- | --- | --- |
| Lifecycle hooks | Hooks can be registered only in Rust | [#235](https://github.com/Goldziher/spikard/issues/235) |
| Dependency injection | Dependencies can be registered only in Rust | [#236](https://github.com/Goldziher/spikard/issues/236) |
| SSE | Event producers can be written only in Rust | [#237](https://github.com/Goldziher/spikard/issues/237) |
| WebSocket | WebSocket handlers can be written only in Rust | [#238](https://github.com/Goldziher/spikard/issues/238) |
| OpenAPI-generated project | `spikard generate openapi` writes one file whose handlers are stubs, so it has no place for your own handlers, and CI does not build that file against the package | [#327](https://github.com/Goldziher/spikard/issues/327), [#340](https://github.com/Goldziher/spikard/issues/340) |
| Agent tool server | The package cannot serve routes as MCP tools yet | [#361](https://github.com/Goldziher/spikard/issues/361), [#372](https://github.com/Goldziher/spikard/issues/372) |
