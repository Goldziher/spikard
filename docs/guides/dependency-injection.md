# Dependency Injection

The Rust crate resolves the dependencies that a route declares before its handler runs. It is always
compiled in; no Cargo feature is needed. Python has `app.provide` (below). The other language bindings have no dependency injection API.

## Core Concepts

- **Dependencies are named**: Declare what your handler needs by key (e.g., `"db_pool"`, `"config"`)
- **Resolution is per-route**: Specify dependencies on each route builder
- **Scope**: Container owns all dependency instances; resolution happens at request-time

## How It Works

1. Register values and factories on `ServerConfig::builder()` with `provide_value` and `provide_factory`
2. Call `build()?`; it returns an error if a key was registered twice
3. Pass the config to `App::new().config(config)`
4. On each route, declare dependencies via `handler_dependencies(vec!["key1".into(), "key2".into()])`
5. At request-time, the container resolves them, and the handler reads them from `ctx.dependencies()`

## Example (Rust)

--8<-- "snippets/rust/dependency_injection.md"

## Example (Python)

Call `app.provide(name, value_or_factory)` before you register the routes that use the dependency. A handler gets it
in the parameter called `name`. A callable is a factory without arguments, called once for the application, or for
each request with `scope="request"`. An `async def` factory needs an `async def` handler. A factory that raises gives
a 500 problem response. A parameter whose name is not registered when the route is added is read from the request, by
default from the query string.

--8<-- "snippets/python/dependency-injection/app.md"

## Notes (Rust)

- Dependencies are resolved per-request (not cached globally unless you implement caching within the factory)
- Circular or missing dependencies fail fast with clear errors
