<?php

declare(strict_types=1);

// region: test
use PHPUnit\Framework\TestCase;

require_once __DIR__ . '/../Calculator.php';

final class TestingTest extends TestCase
{
    public function test_the_handler_adds_the_numbers(): void
    {
        self::assertSame(['sum' => 5], Calculator::add(new Numbers(left: 2, right: 3)));
    }

    public function test_the_route_adds_the_numbers(): void
    {
        $probe = stream_socket_server('tcp://127.0.0.1:0');
        $address = stream_socket_get_name($probe, false);
        fclose($probe);
        // SPIKARD_PHP_EXTENSION is only for an extension that php.ini does not load.
        $extension = getenv('SPIKARD_PHP_EXTENSION');
        $options = $extension === false ? [] : ['-d', "extension={$extension}"];
        $server = proc_open(
            [PHP_BINARY, ...$options, __DIR__ . '/../app.php'],
            [1 => STDERR, 2 => STDERR],
            $pipes,
            env_vars: [...getenv(), 'SPIKARD_SERVER_PORT' => explode(':', $address)[1]],
        );

        try {
            $curl = curl_init("http://{$address}/sum");
            curl_setopt_array($curl, [
                CURLOPT_POSTFIELDS => '{"left":4,"right":5}',
                CURLOPT_HTTPHEADER => ['content-type: application/json'],
                CURLOPT_RETURNTRANSFER => true,
            ]);
            for ($attempt = 0; $attempt < 300 && ($body = curl_exec($curl)) === false; $attempt++) {
                usleep(100_000);
            }

            self::assertSame(200, curl_getinfo($curl, CURLINFO_RESPONSE_CODE));
            self::assertSame(['sum' => 9], json_decode($body, true));
        } finally {
            proc_terminate($server, 9);
            proc_close($server);
        }
    }
}

// endregion
