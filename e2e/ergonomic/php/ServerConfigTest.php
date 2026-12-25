<?php

declare(strict_types=1);

use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\TestCase;
use Spikard\Php\RouteBuilder;
use Spikard\Php\ServerConfig;

/**
 * Checks that the server a PHP App starts uses the configuration of that App.
 *
 * Each server runs in its own process, because App::run() does not return. Run with
 * `php run_tests.php --no-configuration --bootstrap vendor/autoload.php ../ergonomic/php` in e2e/php,
 * which loads the extension under test and exports ALEF_PHP_EXTENSION_PATH.
 */
final class ServerConfigTest extends TestCase
{
    private const float START_TIMEOUT_SECONDS = 15.0;

    private const int LARGE_FIELD_BYTES = 5 * 1024 * 1024;

    /** @var resource|null */
    private $server = null;

    private int $port = 0;

    protected function tearDown(): void
    {
        if ($this->server !== null) {
            proc_terminate($this->server);
            proc_close($this->server);
            $this->server = null;
        }
    }

    public function test_the_server_binds_the_configured_port_and_applies_the_configured_option(): void
    {
        $this->startServer(['enableRequestId' => true]);

        [$status, $headers, $body] = $this->request('POST', '/users', ['name' => 'Alice', 'age' => 30]);

        self::assertSame(200, $status);
        $user = json_decode($body, true);
        self::assertIsArray($user);
        ksort($user);
        self::assertSame(['age' => 30, 'name' => 'Alice'], $user);
        self::assertMatchesRegularExpression('/^x-request-id: \S+$/mi', $headers);
    }

    public function test_an_option_that_is_not_set_keeps_its_default(): void
    {
        $this->startServer([]);

        [$status, $headers] = $this->request('POST', '/users', ['name' => 'Alice', 'age' => 30]);

        self::assertSame(200, $status);
        self::assertStringNotContainsStringIgnoringCase('x-request-id', $headers);
    }

    public function test_the_core_rejects_a_body_that_does_not_match_the_dto(): void
    {
        $this->startServer([]);

        [$status] = $this->request('POST', '/users', ['name' => 'Bob', 'age' => 'not-a-number']);

        self::assertSame(422, $status);
    }

    /** The server runs with the default `memory_limit` of PHP, 128M. */
    public function test_a_large_body_does_not_stop_the_server(): void
    {
        $this->startServer(['maxBodySize' => 2 * self::LARGE_FIELD_BYTES]);

        $name = str_repeat('a', self::LARGE_FIELD_BYTES);
        [$large, , $body] = $this->request('POST', '/users', ['name' => $name, 'age' => 30]);
        [$next] = $this->request('POST', '/users', ['name' => 'Alice', 'age' => 30]);

        self::assertSame(200, $large);
        self::assertGreaterThan(self::LARGE_FIELD_BYTES, strlen($body));
        self::assertSame(200, $next);
    }

    public function test_the_server_answers_after_a_handler_threw(): void
    {
        $this->startServer([]);

        [$failed] = $this->request('GET', '/throw');
        [$next] = $this->request('POST', '/users', ['name' => 'Alice', 'age' => 30]);

        self::assertSame(500, $failed);
        self::assertSame(200, $next);
    }

    public function test_exit_in_a_handler_ends_the_process_with_its_status(): void
    {
        $this->startServer([]);

        $this->request('GET', '/exit');

        self::assertSame(3, $this->waitForExit());
    }

    #[DataProvider('invalidConfigurations')]
    public function test_an_invalid_configuration_names_the_field(string $json, string $message): void
    {
        $this->expectException(Exception::class);
        $this->expectExceptionMessage($message);

        app_run([], $json);
    }

    #[DataProvider('invalidConfigurations')]
    public function test_the_router_rejects_an_invalid_configuration(string $json, string $message): void
    {
        $this->expectException(Exception::class);
        $this->expectExceptionMessage($message);

        app_into_router([], $json);
    }

    public function test_the_router_is_built_from_registrations_and_a_configuration(): void
    {
        $this->expectNotToPerformAssertions();

        $registration = ['route', [new RouteBuilder('Get', '/x')], static fn(): array => []];

        app_into_router([$registration], '{"port":9000}');
    }

    /** @return iterable<string, array{string, string}> */
    public static function invalidConfigurations(): iterable
    {
        yield 'wrong type' => ['{"host":"127.0.0.1","port":"x"}', 'invalid server configuration: `port`: '];
        yield 'more than one worker' => ['{"workers":2}', 'invalid server configuration: `workers`: '];
        yield 'not JSON' => ['{', 'invalid server configuration: '];
    }

    public function test_a_negative_limit_is_rejected(): void
    {
        $config = ServerConfig::from_json('{"maxBodySize":-1}');

        $this->expectException(Exception::class);
        $this->expectExceptionMessage('invalid server configuration: `max_body_size` must not be negative');

        app_config_json($config);
    }

    public function test_the_encoded_configuration_leaves_out_unset_options(): void
    {
        $config = ServerConfig::from_json('{"port":9000,"maxBodySize":null}');

        $fields = json_decode(app_config_json($config), true);

        self::assertSame(9000, $fields['port']);
        self::assertArrayNotHasKey('max_body_size', $fields);
        self::assertArrayNotHasKey('compression', $fields);
    }

    /** @param array<string, mixed> $config */
    private function startServer(array $config): void
    {
        $extension = getenv('ALEF_PHP_EXTENSION_PATH');
        self::assertIsString($extension, 'ALEF_PHP_EXTENSION_PATH must name the extension under test');

        $this->port = self::freePort();
        $command = [
            PHP_BINARY,
            '-n',
            '-d',
            'extension=' . $extension,
            __DIR__ . '/server.php',
            json_encode(['port' => $this->port, ...$config], JSON_THROW_ON_ERROR),
        ];
        // SPIKARD_SERVER_PORT would override the configured port.
        $environment = array_diff_key(getenv(), ['SPIKARD_SERVER_PORT' => true]);
        $server = proc_open($command, [1 => STDERR, 2 => STDERR], $pipes, null, $environment);
        self::assertIsResource($server);
        $this->server = $server;

        $deadline = microtime(true) + self::START_TIMEOUT_SECONDS;
        while (microtime(true) < $deadline) {
            $connection = @stream_socket_client($this->address(), $code, $error, 1.0);
            if ($connection !== false) {
                fclose($connection);
                return;
            }
            self::assertTrue(proc_get_status($server)['running'], 'the server ended before it was ready');
            usleep(50_000);
        }
        self::fail('the server did not listen on the configured port');
    }

    /**
     * @param array<string, mixed>|null $payload
     * @return array{int, string, string} status, header lines, body
     */
    private function request(string $method, string $path, ?array $payload = null): array
    {
        $body = $payload === null ? '' : json_encode($payload, JSON_THROW_ON_ERROR);
        $lines = ["{$method} {$path} HTTP/1.1", "Host: 127.0.0.1:{$this->port}", 'Connection: close'];
        if ($payload !== null) {
            $lines[] = 'Content-Type: application/json';
            $lines[] = 'Content-Length: ' . strlen($body);
        }

        $connection = stream_socket_client($this->address(), $code, $error, 5.0);
        self::assertIsResource($connection, (string) $error);
        stream_set_timeout($connection, 5);
        fwrite($connection, implode("\r\n", $lines) . "\r\n\r\n" . $body);
        $response = (string) stream_get_contents($connection);
        fclose($connection);

        [$head, $content] = explode("\r\n\r\n", $response, 2) + ['', ''];
        $status = preg_match('#^HTTP/1\.1 (\d{3})#', $head, $matches) === 1 ? (int) $matches[1] : 0;

        return [$status, str_replace("\r\n", "\n", $head), $content];
    }

    private function waitForExit(): int
    {
        self::assertIsResource($this->server);
        $deadline = microtime(true) + 5.0;
        do {
            $status = proc_get_status($this->server);
            if (!$status['running']) {
                return $status['exitcode'];
            }
            usleep(20_000);
        } while (microtime(true) < $deadline);

        self::fail('the server is still running');
    }

    private function address(): string
    {
        return "tcp://127.0.0.1:{$this->port}";
    }

    private static function freePort(): int
    {
        $socket = stream_socket_server('tcp://127.0.0.1:0');
        self::assertIsResource($socket);
        $name = (string) stream_socket_get_name($socket, false);
        fclose($socket);

        return (int) substr((string) strrchr($name, ':'), 1);
    }
}
