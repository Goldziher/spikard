# Streaming

A WebSocket route that echoes, and a server-sent events route that resumes after `Last-Event-ID`. The tests in
`spec/streaming_spec.rb` serve the application with the test client of the package.

Run it from the repository root:

```bash
BUNDLE_GEMFILE=examples/ruby/Gemfile bundle exec ruby examples/ruby/streaming/app.rb
```

The server listens on `http://127.0.0.1:8000`. In another terminal:

```bash
curl --no-buffer http://127.0.0.1:8000/count -H 'last-event-id: 4'
```

The server sends the three events after event 4 and ends the response:

```text
data: {"number":5}
event: count
id: 5

data: {"number":6}
event: count
id: 6

data: {"number":7}
event: count
id: 7

```

Run only the tests of this example:

```bash
BUNDLE_GEMFILE=examples/ruby/Gemfile bundle exec rspec examples/ruby/streaming
```

The summary reports 2 passed tests.
