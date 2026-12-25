<?php

declare(strict_types=1);

namespace Spikard\Tests;

use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\TestCase;

/**
 * Sends requests to an App on a real server, which runs in its own process because App::run() does
 * not return.
 */
final class AppTest extends TestCase
{
    use LocatesExtension;

    private const float START_TIMEOUT_SECONDS = 15.0;

    /** @var resource|null */
    private static $server = null;

    private static int $port = 0;

    public static function setUpBeforeClass(): void
    {
        self::$port = self::freePort();
        $command = [
            PHP_BINARY,
            '-n',
            '-d',
            'extension=' . self::extension(),
            __DIR__ . '/server.php',
            (string) self::$port,
        ];
        // SPIKARD_SERVER_PORT would override the configured port.
        $environment = array_diff_key(getenv(), ['SPIKARD_SERVER_PORT' => true]);
        $server = proc_open($command, [1 => STDERR, 2 => STDERR], $pipes, null, $environment);
        self::assertIsResource($server);
        self::$server = $server;

        $deadline = microtime(true) + self::START_TIMEOUT_SECONDS;
        while (microtime(true) < $deadline) {
            $connection = @fsockopen('127.0.0.1', self::$port, $code, $error, 1.0);
            if ($connection !== false) {
                fclose($connection);
                return;
            }
            self::assertTrue(proc_get_status($server)['running'], 'the server ended before it was ready');
            usleep(50_000);
        }
        self::fail('the server did not listen on the configured port');
    }

    public static function tearDownAfterClass(): void
    {
        if (self::$server !== null) {
            proc_terminate(self::$server);
            proc_close(self::$server);
            self::$server = null;
        }
    }

    public function test_the_handler_receives_the_body_as_the_dto_with_its_defaults(): void
    {
        [$status, , $body] = $this->request('POST', '/orders', ['sku' => 'a-1', 'quantity' => 2]);

        self::assertSame(200, $status);
        self::assertEquals(
            [
                'class' => 'Spikard\Tests\Order',
                'order' => ['sku' => 'a-1', 'quantity' => 2, 'price' => 1.5, 'gift' => false, 'tags' => []],
            ],
            json_decode($body, true),
        );
    }

    public function test_a_returned_dto_is_the_body_of_the_response(): void
    {
        $order = ['sku' => 'a-1', 'quantity' => 2, 'price' => 2.5, 'gift' => true, 'tags' => ['x', 'y']];

        [$status, , $body] = $this->request('PUT', '/orders', $order);

        self::assertSame(200, $status);
        self::assertEquals($order, json_decode($body, true));
    }

    public function test_a_delete_route_receives_its_declared_body(): void
    {
        $order = ['sku' => 'a-1', 'quantity' => 2, 'price' => 2.5, 'gift' => true, 'tags' => ['x', 'y']];

        [$status, , $body] = $this->request('DELETE', '/orders', $order);

        self::assertSame(200, $status);
        self::assertEquals($order, json_decode($body, true));
    }

    public function test_the_core_validates_the_body_of_a_delete_request(): void
    {
        [$status, , $body] = $this->request('DELETE', '/orders', ['sku' => 'a-1']);

        self::assertSame(422, $status);
        self::assertSame([['body', 'quantity']], self::errorLocations($body));
    }

    public function test_route_registers_any_method_with_its_middleware(): void
    {
        [$status, $headers, $body] = $this->request('PATCH', '/orders', ['sku' => 'a-1', 'quantity' => 2]);

        self::assertSame([200, 'a-1'], [$status, $body]);
        self::assertMatchesRegularExpression('/^x-request-id: \S+$/mi', $headers);
    }

    /** @param array<string, mixed> $order */
    #[DataProvider('invalidOrders')]
    public function test_the_core_rejects_a_body_that_the_derived_schema_excludes(array $order, string $field): void
    {
        [$status, , $body] = $this->request('POST', '/orders', $order);

        self::assertSame(422, $status);
        self::assertSame([['body', $field]], self::errorLocations($body));
    }

    /** @return iterable<string, array{array<string, mixed>, string}> */
    public static function invalidOrders(): iterable
    {
        yield 'missing int' => [['sku' => 'a-1'], 'quantity'];
        yield 'string for int' => [['sku' => 'a-1', 'quantity' => 'two'], 'quantity'];
        yield 'int for string' => [['sku' => 1, 'quantity' => 2], 'sku'];
        yield 'string for float' => [['sku' => 'a-1', 'quantity' => 2, 'price' => 'low'], 'price'];
        yield 'string for bool' => [['sku' => 'a-1', 'quantity' => 2, 'gift' => 'yes'], 'gift'];
        yield 'string for array' => [['sku' => 'a-1', 'quantity' => 2, 'tags' => 'x'], 'tags'];
    }

    public function test_path_query_header_and_cookie_values_are_bound_with_their_types(): void
    {
        [$status, , $body] = $this->request(
            'GET',
            '/items/7?limit=3',
            null,
            [
                'X-Request-Source: cli',
                'Cookie: session=abc',
            ],
        );

        self::assertSame(200, $status);
        self::assertEquals(
            ['id' => 7, 'limit' => 3, 'x_request_source' => 'cli', 'session' => 'abc'],
            json_decode($body, true),
        );
    }

    public function test_every_parameter_that_the_schema_excludes_is_reported(): void
    {
        [$status, , $body] = $this->request('GET', '/items/seven?limit=many');

        self::assertSame(422, $status);
        self::assertSame(
            [
                ['cookie',  'session'],
                ['headers', 'x-request-source'],
                ['path',    'id'],
                ['query',   'limit'],
            ],
            self::errorLocations($body),
        );
    }

    public function test_an_envelope_sets_the_status_the_headers_and_the_body(): void
    {
        [$status, $headers, $body] = $this->request('GET', '/teapot');

        self::assertSame([418, 'short and stout'], [$status, $body]);
        self::assertMatchesRegularExpression('/^x-kind: teapot$/mi', $headers);
    }

    public function test_an_envelope_can_have_no_content(): void
    {
        [$status, , $body] = $this->request('GET', '/empty');

        self::assertSame([204, ''], [$status, $body]);
    }

    public function test_an_exception_in_a_handler_is_a_fixed_problem_and_the_server_keeps_running(): void
    {
        [$failed, , $problem] = $this->request('GET', '/throw');
        [$next] = $this->request('GET', '/teapot');

        self::assertSame([500, 418], [$failed, $next]);
        self::assertSame('The server failed to process the request', json_decode($problem, true)['detail']);
        self::assertStringNotContainsString('refused', $problem);
    }

    /** @return list<list<string>> */
    private static function errorLocations(string $body): array
    {
        $locations = array_column(json_decode($body, true, 512, JSON_THROW_ON_ERROR)['errors'], 'loc');
        sort($locations);

        return $locations;
    }

    /**
     * @param array<string, mixed>|null $payload
     * @param list<string>              $headers
     * @return array{int, string, string} status, header lines, body
     */
    private function request(string $method, string $path, ?array $payload = null, array $headers = []): array
    {
        $body = $payload === null ? '' : json_encode($payload, JSON_THROW_ON_ERROR);
        $lines = ["{$method} {$path} HTTP/1.1", 'Host: 127.0.0.1', 'Connection: close', ...$headers];
        if ($payload !== null) {
            $lines[] = 'Content-Type: application/json';
            $lines[] = 'Content-Length: ' . strlen($body);
        }

        $connection = fsockopen('127.0.0.1', self::$port, $code, $error, 5.0);
        self::assertIsResource($connection, (string) $error);
        stream_set_timeout($connection, 5);
        fwrite($connection, implode("\r\n", $lines) . "\r\n\r\n" . $body);
        $response = (string) stream_get_contents($connection);
        fclose($connection);

        [$head, $content] = explode("\r\n\r\n", $response, 2) + ['', ''];
        $status = preg_match('#^HTTP/1\.1 (\d{3})#', $head, $matches) === 1 ? (int) $matches[1] : 0;

        return [$status, str_replace("\r\n", "\n", $head), $content];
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
