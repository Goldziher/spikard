<?php

declare(strict_types=1);

namespace Examples\Support;

use PHPUnit\Framework\TestCase;
use ReflectionClass;

/**
 * Starts the `app.php` of the example that a test belongs to, and stops it after the test.
 */
abstract class ExampleTestCase extends TestCase
{
    /** @var list<ExampleServer> */
    private array $servers = [];

    protected function tearDown(): void
    {
        foreach ($this->servers as $server) {
            $server->stop();
        }
        $this->servers = [];
    }

    protected static function appPath(): string
    {
        $test = new ReflectionClass(static::class);

        return dirname((string) $test->getFileName(), 2) . '/app.php';
    }

    /**
     * Start the example, with extra environment variables.
     *
     * @param array<string, string> $env
     */
    protected function start(array $env = []): ExampleServer
    {
        $server = new ExampleServer(self::appPath(), $env);
        $this->servers[] = $server;
        $server->waitUntilReady();

        return $server;
    }
}
