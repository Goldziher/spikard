<?php

declare(strict_types=1);

/**
 * The application that AppTest starts and sends requests to. The argument is the port.
 */

namespace Spikard\Tests;

require __DIR__ . '/../vendor/autoload.php';

use DomainException;
use Spikard\App;
use Spikard\Php\RouteBuilder;
use Spikard\Php\ServerConfig;
use stdClass;

final readonly class Order
{
    /** @param list<string> $tags */
    public function __construct(
        public string $sku,
        public int $quantity,
        public float $price = 1.5,
        public bool $gift = false,
        public array $tags = [],
    ) {}
}

$parameters = [
    'type' => 'object',
    'properties' => [
        'id' => ['type' => 'integer', 'source' => 'path'],
        'limit' => ['type' => 'integer', 'source' => 'query'],
        'x_request_source' => ['type' => 'string', 'source' => 'header'],
        'session' => ['type' => 'string', 'source' => 'cookie'],
    ],
    'required' => ['id', 'x_request_source', 'session'],
];
$item = new RouteBuilder('Get', '/items/{id}');
$item = $item->paramsSchemaJson(json_encode($parameters, JSON_THROW_ON_ERROR));

$app = new App(ServerConfig::from_json(json_encode(['port' => (int) $argv[1]], JSON_THROW_ON_ERROR)));
$app->post(
    '/orders',
    static fn(Order $order): array => ['class' => $order::class, 'order' => $order],
    body: Order::class,
);
$app->put('/orders', static fn(Order $order): Order => $order, body: Order::class);
$app->delete('/orders', static fn(Order $order): Order => $order, body: Order::class);
$app->route('patch', '/orders', static fn(Order $order): string => $order->sku, Order::class, ['requestId' => true]);
$app->registerRoute($item, static fn(array $request): array => [
    'status_code' => 200,
    'content' => $request['validated_params'],
    'headers' => new stdClass(),
]);
$app->get('/teapot', static fn(): array => [
    'status_code' => 418,
    'content' => 'short and stout',
    'headers' => ['x-kind' => 'teapot'],
]);
$app->get('/empty', static fn(): array => ['status_code' => 204, 'content' => null, 'headers' => []]);
$app->get('/throw', static fn(): never => throw new DomainException('refused by the handler'));

$app->run();
