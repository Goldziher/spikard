# OpenAPI-generated project

A server whose models, routes and client come from [`openapi.yaml`](openapi.yaml), with one handler written by hand.

This command wrote [`api/`](api/). Run it in this directory, with `spikard` from the `spikard-cli` crate:

```bash
spikard generate openapi openapi.yaml --lang ruby --output api
```

The generator owns `models.rb`, `routes.rb`, `client.rb` and `operations_spec.rb`: run the command again after a change to the
document, and add `--check` in CI to fail when they are out of date. It writes `handlers.rb` once and never overwrites it, so
[`api/handlers.rb`](api/handlers.rb) holds the code of the application.

Run it from the repository root:

```bash
export BUNDLE_GEMFILE=examples/ruby/Gemfile
bundle exec ruby examples/ruby/openapi/app.rb
```

The server listens on `http://127.0.0.1:8000`.

A valid order gets status 201:

```bash
curl http://127.0.0.1:8000/orders -H 'content-type: application/json' -d '{"item":"tea","quantity":2}'
```

```json
{"item":"tea","total":6}
```

An order with a missing or mistyped property gets status 422 and never reaches the handler:

```bash
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8000/orders -H 'content-type: application/json' -d '{"item":"tea","quantity":"two"}'
```

```text
422
```

The gem does not check limits such as `minimum` yet, only the types. `Order` in [`api/models.rb`](api/models.rb) refuses a
quantity of 0, so the handler does not run, but the request gets status 500 and not 422. See
[#234](https://github.com/Goldziher/spikard/issues/234).
