# Testing

> [!WARNING]
> This program does not work with the current source. See [PHP examples](../README.md).

The handler is a class of its own in `Calculator.php`, so a test can call it without a server. A second test runs the
program on a free port. Both are in `tests/TestingTest.php`.

Run it from the repository root, after the [setup](../README.md#setup):

```bash
php examples/php/testing/app.php
```

The server listens on `http://127.0.0.1:8000`.

In another terminal:

```bash
curl http://127.0.0.1:8000/sum -H 'content-type: application/json' -d '{"left":2,"right":3}'
```

```json
{"sum":5}
```

Run only the tests of this example:

```bash
php examples/php/vendor/bin/phpunit --configuration examples/php/phpunit.xml examples/php/testing/tests
```

The output ends with `OK (2 tests, 3 assertions)`. The package has no in-process test client for an application yet, see
[#239](https://github.com/Goldziher/spikard/issues/239).
