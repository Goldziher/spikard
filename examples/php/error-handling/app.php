<?php

declare(strict_types=1);

// Failures answered as RFC 9457 problem details.

// region: app
require __DIR__ . '/../vendor/autoload.php';

use Spikard\App;
use Spikard\Php\RouteBuilder;
use Spikard\Php\ServerConfig;

const ORDERS = ['1' => 'open', '2' => 'shipped'];

/**
 * Build a response. `status_code`, `content` and `headers` are all required.
 *
 * @param array<string, mixed>  $content
 * @param array<string, string> $headers
 */
function respond(int $status, array $content, array $headers = []): array
{
    return ['status_code' => $status, 'content' => $content, 'headers' => $headers];
}

function problem(int $status, string $type, string $title, string $detail): array
{
    return respond(
        $status,
        ['type' => $type, 'title' => $title, 'status' => $status, 'detail' => $detail],
        ['content-type' => 'application/problem+json'],
    );
}

function not_found(): array
{
    return problem(404, 'https://example.com/problems/no-order', 'Order Not Found', 'There is no such order');
}

$port = (int) (getenv('PORT') ?: 8000);
$app = new App();
$app->config(ServerConfig::from_json(json_encode(['port' => $port])));

// A handler of `registerRoute` gets the whole request, so it can read the path parameters.
$app->registerRoute(new RouteBuilder('Get', '/orders/{order_id}'), static function (array $request): array {
    $status = ORDERS[$request['path_params']['order_id']] ?? null;

    return $status === null ? not_found() : respond(200, ['status' => $status]);
});

$app->registerRoute(new RouteBuilder('Delete', '/orders/{order_id}'), static function (array $request): array {
    return match (ORDERS[$request['path_params']['order_id']] ?? null) {
        null => not_found(),
        'shipped' => problem(
            409,
            'https://example.com/problems/order-shipped',
            'Order Already Shipped',
            'A shipped order cannot be cancelled',
        ),
        default => respond(200, ['status' => 'cancelled']),
    };
});

$app->run();

// endregion
