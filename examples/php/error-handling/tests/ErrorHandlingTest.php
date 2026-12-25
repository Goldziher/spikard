<?php

declare(strict_types=1);

namespace Examples\ErrorHandling;

use Examples\Support\ExampleTestCase;

final class ErrorHandlingTest extends ExampleTestCase
{
    public function test_a_known_order_is_returned(): void
    {
        $response = $this->start()->request('GET', '/orders/1');

        self::assertSame(200, $response->status);
        self::assertSame(['status' => 'open'], $response->json());
    }

    public function test_an_unknown_order_is_a_not_found_problem(): void
    {
        $response = $this->start()->request('GET', '/orders/9');

        self::assertSame(404, $response->status);
        self::assertSame('application/problem+json', $response->contentType);
        self::assertEquals(
            [
                'type' => 'https://example.com/problems/no-order',
                'title' => 'Order Not Found',
                'status' => 404,
                'detail' => 'There is no such order',
            ],
            $response->json(),
        );
    }

    public function test_the_cancellation_of_a_shipped_order_is_a_conflict(): void
    {
        $server = $this->start();

        $conflict = $server->request('DELETE', '/orders/2');
        self::assertSame(409, $conflict->status);
        self::assertSame('application/problem+json', $conflict->contentType);
        self::assertSame('Order Already Shipped', $conflict->json()['title']);

        $cancelled = $server->request('DELETE', '/orders/1');
        self::assertSame(200, $cancelled->status);
        self::assertSame(['status' => 'cancelled'], $cancelled->json());
    }
}
