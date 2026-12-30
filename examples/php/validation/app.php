<?php

declare(strict_types=1);

// A request body checked against the constructor of a class.

// region: app
require __DIR__ . '/../vendor/autoload.php';

use Spikard\App;
use Spikard\Php\ServerConfig;

final readonly class Order
{
    public function __construct(
        public string $item,
        public int $quantity,
    ) {}
}

$port = (int) (getenv('PORT') ?: 8000);
$app = new App();
$app->config(ServerConfig::from_json(json_encode(['port' => $port])));

// An invalid body gets a 422 response and never reaches the handler.
$app->post('/orders', static fn(Order $order): Order => $order, body: Order::class);

$app->run();

// endregion
