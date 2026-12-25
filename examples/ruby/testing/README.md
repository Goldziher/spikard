# Testing

`app.rb` starts the server only when it is the program, so a test can load it and call the handler. A second test runs
the program on a free port. Both are in `spec/testing_spec.rb`.

Run it from the repository root:

```bash
export BUNDLE_GEMFILE=examples/ruby/Gemfile
bundle exec ruby examples/ruby/testing/app.rb
```

The server listens on `http://127.0.0.1:8000`.

In another terminal:

```bash
curl http://127.0.0.1:8000/sum -H 'content-type: application/json' -d '{"numbers":[1,2,3]}'
```

```json
{"sum":6}
```

Run only the tests of this example:

```bash
bundle exec rspec examples/ruby/testing
```

The summary reports `2 examples, 0 failures`. The package has no in-process test client for an application yet, see
[#239](https://github.com/Goldziher/spikard/issues/239).
