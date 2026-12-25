<?php

declare(strict_types=1);

namespace Examples\Support;

use RuntimeException;

/**
 * Runs an example on a free port and calls it over HTTP.
 */
final class ExampleServer
{
    private const string HOST = '127.0.0.1';
    private const int STARTUP_SECONDS = 30;
    private const int STOP_SECONDS = 10;
    private const int REQUEST_SECONDS = 20;
    private const int POLL_MICROSECONDS = 50_000;
    private const int SIGKILL = 9;

    private readonly int $port;

    /** @var resource */
    private $process;

    /** @param array<string, string> $env */
    public function __construct(string $app, array $env = [])
    {
        $this->port = self::freePort();
        $process = proc_open(self::command($app), [1 => STDERR, 2 => STDERR], $pipes, env_vars: [
            ...getenv(),
            ...$env,
            'SPIKARD_SERVER_PORT' => (string) $this->port,
        ]);
        if ($process === false) {
            throw new RuntimeException("cannot start {$app}");
        }
        $this->process = $process;
    }

    /**
     * The command that runs an example. SPIKARD_PHP_EXTENSION names an extension that php.ini does not load.
     *
     * @return list<string>
     */
    public static function command(string $app): array
    {
        $extension = getenv('SPIKARD_PHP_EXTENSION');

        return $extension === false ? [PHP_BINARY, $app] : [PHP_BINARY, '-d', "extension={$extension}", $app];
    }

    /** Wait until the server accepts a connection. */
    public function waitUntilReady(): void
    {
        $deadline = microtime(true) + self::STARTUP_SECONDS;
        while (!$this->acceptsConnection()) {
            if (!$this->isRunning()) {
                throw new RuntimeException('the example exited before it was ready');
            }
            if (microtime(true) > $deadline) {
                throw new RuntimeException('the example did not start in time');
            }
            usleep(self::POLL_MICROSECONDS);
        }
    }

    /**
     * Send one request and return the response.
     *
     * @param array<string, string> $headers
     */
    public function request(string $method, string $path, ?string $body = null, array $headers = []): Response
    {
        if ($body !== null) {
            $headers = ['content-type' => 'application/json', ...$headers];
        }
        $lines = array_map(
            static fn(string $name, string $value): string => "{$name}: {$value}",
            array_keys($headers),
            $headers,
        );
        $context = stream_context_create(['http' => [
            'method' => $method,
            'header' => $lines,
            'content' => $body ?? '',
            'ignore_errors' => true,
            'timeout' => self::REQUEST_SECONDS,
        ]]);
        $stream = fopen('http://' . self::HOST . ":{$this->port}{$path}", 'rb', context: $context);
        if ($stream === false) {
            throw new RuntimeException("no response to {$method} {$path}");
        }
        $received = stream_get_meta_data($stream)['wrapper_data'];
        $content = (string) stream_get_contents($stream);
        fclose($stream);

        return self::parse($received, $content);
    }

    public function stop(): void
    {
        if ($this->isRunning()) {
            proc_terminate($this->process);
        }
        $deadline = microtime(true) + self::STOP_SECONDS;
        while ($this->isRunning() && microtime(true) < $deadline) {
            usleep(self::POLL_MICROSECONDS);
        }
        if ($this->isRunning()) {
            proc_terminate($this->process, self::SIGKILL);
        }
        proc_close($this->process);
    }

    private static function freePort(): int
    {
        $probe = stream_socket_server('tcp://' . self::HOST . ':0');
        if ($probe === false) {
            throw new RuntimeException('there is no free port');
        }
        $name = (string) stream_socket_get_name($probe, false);
        fclose($probe);

        return (int) substr($name, (int) strrpos($name, ':') + 1);
    }

    /** @param list<string> $received The status line and the headers. */
    private static function parse(array $received, string $body): Response
    {
        $status = (int) explode(' ', $received[0])[1];
        $contentType = '';
        foreach ($received as $line) {
            if (stripos($line, 'content-type:') === 0) {
                $contentType = trim(substr($line, strlen('content-type:')));
            }
        }

        return new Response($status, $contentType, $body);
    }

    private function isRunning(): bool
    {
        return proc_get_status($this->process)['running'];
    }

    private function acceptsConnection(): bool
    {
        // A refused connection is the expected answer until the server is ready. ~keep
        set_error_handler(static fn(): bool => true);
        try {
            $socket = stream_socket_client('tcp://' . self::HOST . ":{$this->port}", timeout: 1);
        } finally {
            restore_error_handler();
        }
        if ($socket === false) {
            return false;
        }
        fclose($socket);

        return true;
    }
}
