<?php

declare(strict_types=1);

namespace Examples\Validation;

use Examples\Support\ExampleTestCase;

final class ValidationTest extends ExampleTestCase
{
    public function test_a_valid_order_reaches_the_handler(): void
    {
        $response = $this->start()->request('POST', '/orders', '{"item":"tea","quantity":2}');

        self::assertSame(200, $response->status);
        self::assertSame(['item' => 'tea', 'quantity' => 2], $response->json());
    }

    public function test_every_invalid_field_is_reported(): void
    {
        $response = $this->start()->request('POST', '/orders', '{"quantity":"two"}');

        self::assertSame(422, $response->status);
        $problem = $response->json();
        self::assertSame('Request Validation Failed', $problem['title']);
        self::assertSame('2 validation errors in request', $problem['detail']);
        self::assertEqualsCanonicalizing(
            [
                [['body', 'item'], 'missing'],
                [['body', 'quantity'], 'int_parsing'],
            ],
            array_map(static fn(array $error): array => [$error['loc'], $error['type']], $problem['errors']),
        );
    }

    public function test_malformed_json_is_a_bad_request(): void
    {
        $response = $this->start()->request('POST', '/orders', '{"item":');

        self::assertSame(400, $response->status);
        self::assertSame('Invalid JSON in request body', $response->json()['detail']);
    }
}
