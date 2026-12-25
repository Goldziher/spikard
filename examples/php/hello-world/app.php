<?php

declare(strict_types=1);

// A route that returns JSON.

// region: app
require __DIR__ . '/../vendor/autoload.php';

use Spikard\App;
use Spikard\Php\ServerConfig;

$port = (int) (getenv('PORT') ?: 8000);
$app = new App();
$app->config(ServerConfig::from_json(json_encode(['port' => $port])));

$app->get('/hello', static fn(): array => ['message' => 'Hello, World!']);

$app->run();

// endregion
