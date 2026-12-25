# Ruby examples

Small applications that use the public API of the `spikard` gem. Each directory holds the program (`app.rb`), its tests
(`spec/`) and a README with the command to run it and the expected output.

| Topic | Shows |
| --- | --- |
| [hello-world](hello-world/) | A route that returns JSON |
| [validation](validation/) | A request body checked against a `Dry::Struct` |
| [auth](auth/) | JWT, role and API key checks per route |
| [error-handling](error-handling/) | RFC 9457 problem details |
| [testing](testing/) | A handler test and a test over a socket |

Test all of them with `mise run examples:ruby`. The task also compiles the native extension and installs the gems in
`Gemfile`, which the commands in each README need once.

## Not covered yet

| Topic | Why | Tracking issue |
| --- | --- | --- |
| Lifecycle hooks | Hooks can be registered only in Rust | [#235](https://github.com/Goldziher/spikard/issues/235) |
| Dependency injection | Dependencies can be registered only in Rust | [#236](https://github.com/Goldziher/spikard/issues/236) |
| SSE | Event producers can be written only in Rust | [#237](https://github.com/Goldziher/spikard/issues/237) |
| WebSocket | WebSocket handlers can be written only in Rust | [#238](https://github.com/Goldziher/spikard/issues/238) |
| OpenAPI-generated project | `spikard generate openapi` writes one file whose handlers are stubs, so it has no place for your own handlers, and CI does not build that file against the gem | [#327](https://github.com/Goldziher/spikard/issues/327), [#340](https://github.com/Goldziher/spikard/issues/340) |
| Agent tool server | The gem cannot serve routes as MCP tools yet | [#361](https://github.com/Goldziher/spikard/issues/361), [#372](https://github.com/Goldziher/spikard/issues/372) |
