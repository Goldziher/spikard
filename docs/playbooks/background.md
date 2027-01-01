# Background Tasks

Offload non-critical work from request handlers to maintain fast response times and improve reliability.

## Enqueue work

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)).

=== "Rust"

    A handler that leaves the work to a Tokio task. Such a task is lost when the process stops.

    --8<-- "snippets/rust/background/app.md"

## Error Recovery Patterns

Handle failures gracefully with retries and dead letter queues.

=== "Python"

    --8<-- "snippets/python/background_error_recovery.md"

=== "TypeScript"

    Example pending: see [#387](https://github.com/Goldziher/spikard/issues/387).

=== "Ruby"

    --8<-- "snippets/ruby/background_error_recovery.md"

=== "PHP"

    Example pending: see [#389](https://github.com/Goldziher/spikard/issues/389).

=== "Rust"

    Example pending: see [#391](https://github.com/Goldziher/spikard/issues/391).

## Queue Monitoring

Monitor job health and status in production.

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Testing Background Jobs

Test asynchronous jobs reliably in your test suite.

=== "Python"

    --8<-- "snippets/python/background_testing.md"

=== "TypeScript"

    --8<-- "snippets/typescript/background_testing.md"

=== "Ruby"

    --8<-- "snippets/ruby/background_testing.md"

=== "PHP"

    Example pending: see [#389](https://github.com/Goldziher/spikard/issues/389).

=== "Rust"

    The test calls the application above in process and waits for the task with a time limit.

    --8<-- "snippets/rust/background/test.md"

## Tips

- **Keep request handlers fast**: Enqueue email, notifications, and ETL jobs instead of blocking responses.
- **Use durable queues**: Prefer Redis, SQS, or RabbitMQ over in-process threads for production workloads.
- **Ensure idempotency**: Jobs should be safe to retry. Check if work was already completed before processing.
- **Monitor queue depth**: Alert when queues grow too large or latency increases.
- **Set appropriate timeouts**: Prevent jobs from running indefinitely.
- **Use dead letter queues**: Capture failed jobs for manual investigation.
- **Test both success and failure paths**: Verify retry logic and error handling work as expected.
