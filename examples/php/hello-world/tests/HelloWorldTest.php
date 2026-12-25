<?php

declare(strict_types=1);

namespace Examples\HelloWorld;

use Examples\Support\ExampleTestCase;

final class HelloWorldTest extends ExampleTestCase
{
    public function test_the_route_greets_the_world(): void
    {
        $response = $this->start()->request('GET', '/hello');

        self::assertSame(200, $response->status);
        self::assertSame(['message' => 'Hello, World!'], $response->json());
    }

    public function test_an_unknown_path_is_not_found(): void
    {
        $response = $this->start()->request('GET', '/goodbye');

        self::assertSame(404, $response->status);
        self::assertStringNotContainsString('Hello', $response->body);
    }
}
