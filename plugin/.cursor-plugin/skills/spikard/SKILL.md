---
description: Build an HTTP service with Spikard in Python, TypeScript, Ruby or Rust, with routes, validated request bodies, authentication, problem details and tests, and generate code from OpenAPI, AsyncAPI, OpenRPC, GraphQL, Protobuf and SQL schemas with the Spikard CLI or its MCP server. Use when writing, testing or debugging an application that imports Spikard, or when starting one from an API schema.
license: MIT
metadata:
    author: spikard
    version: "0.18.0"
name: spikard
---

<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:23eb9aa8fa50243393bd7cbdfaabb7867b8bfa918893b81ca481019d7bc487a3
Source-Hash: blake3:bb0fd288f5c7d674b77acf3ab8fb63141930e59188cfcfdac6fa4e12c631117f
Schema-Version: v1
-->

# Build a service with Spikard

Spikard is a web toolkit with a Rust core and packages for other languages. The core does the routing, the validation, the authentication and the middleware, so an application has only handlers and configuration.

Spikard is experimental and pre-1.0. An API can change in any release: when a name in this skill does not exist in the installed package, trust the package.

## Choose the language

Use the language of the project. Read its reference before you write a handler:

- [references/python.md](references/python.md)
- [references/typescript.md](references/typescript.md)
- [references/ruby.md](references/ruby.md)
- [references/rust.md](references/rust.md)
- [references/other-languages.md](references/other-languages.md): the package of every other language

Each of the four references has complete programs: a first route, a validated body, authentication, errors and tests.

## Workflow

1. Declare the type of the request body. The core derives a schema from it and rejects an invalid body before the handler runs.
2. Write the handler. It takes the validated body and the parameters, and returns the response value.
3. Set authentication and other middleware for each route. Do not check a token in a handler.
4. Answer an expected failure with a problem document, as the reference of the language shows.
5. Test the handler, then test the route over HTTP. A test of the handler alone does not cover validation, authentication and status codes.

## Status codes

The core sends these before the handler runs:

| Status | Cause |
| --- | --- |
| 400 | The body is not valid JSON |
| 401 | The credentials are missing or not valid |
| 403 | The caller has valid credentials but not the required role |
| 404 | No route matches the path |
| 422 | The body or a parameter does not match its schema |

A validation failure is always 422, never 400. Its body is an `application/problem+json` document with `type`, `title`, `status`, `detail` and an `errors` array. Use the same media type and fields for the errors of your handlers.

An exception that leaves a handler becomes a 500. Catch the failures you expect, and put no exception text, path or secret into a response.

## Server settings

- The server listens on `127.0.0.1:8000`. The environment variable `SPIKARD_SERVER_PORT` overrides the port of the configuration.
- The host has to be an IP address. The server does not start with `localhost`.
- There is no TLS option. Put a reverse proxy in front of the server.

## What only Rust has

Lifecycle hooks, dependency injection, server-sent events and WebSocket handlers can be written only in Rust. Do not invent an API for them in another language: choose Rust, or solve the task with routes and handlers.

## Start from an API schema

Read [references/codegen.md](references/codegen.md) before you scaffold a project or generate code. For OpenAPI and OpenRPC in Python, Ruby and Rust, and for AsyncAPI in Rust, complete the generated handler file. Do not expect the project of `spikard init` outside Rust, or other generated routes, to run with the current packages: keep the generated models there, and write the handlers as in the reference of the language.

- [references/codegen.md](references/codegen.md): the commands, their options, the errors and the state of the generated code
- [references/mcp-tools.md](references/mcp-tools.md): the same operations as MCP tools, with their parameters

Prefer the MCP tools when the client has a `spikard` server. The CLI does the same.
