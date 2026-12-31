# Testing

> [!WARNING]
> This program does not work with the published 0.18 package. See [C# examples](../README.md).

The handler is a method, so a test can call it with a `Request` that it builds itself, without a server. A second test
serves the app on a free port. Both are in `../tests/TestingTests.cs`.

Run it from the repository root, after the [setup](../README.md#setup):

```bash
dotnet run --project examples/csharp/testing
```

The server listens on `http://127.0.0.1:8000`.

In another terminal:

```bash
curl http://127.0.0.1:8000/sum -H 'content-type: application/json' -d '{"values":[1,2,3]}'
```

```json
{"sum":6}
```

Run only the tests of this example:

```bash
dotnet test examples/csharp/tests --filter TestingTests
```

The output reports two passed tests.
