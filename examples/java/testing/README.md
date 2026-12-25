# Testing

> [!WARNING]
> The tests do not compile with the current source. See [Java examples](../README.md).

The handler is a static method that takes and returns JSON, so a test can call it without a server. A second test serves
the app on a free port. Both are in `test/TestingTest.java`.

Run it from the repository root, after the [setup](../README.md#setup):

```bash
mvn -q -f examples/java/pom.xml compile exec:exec -Dexample=testing.Main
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
mvn -f examples/java/pom.xml -Dtest=TestingTest test
```

The output reports `Tests run: 2, Failures: 0, Errors: 0, Skipped: 0`.
