<?php

declare(strict_types=1);

// An application whose handlers can be tested directly.

// region: app
require __DIR__ . '/../vendor/autoload.php';
require __DIR__ . '/Calculator.php';

use Spikard\App;
use Spikard\Php\ServerConfig;

$port = (int) (getenv('PORT') ?: 8000);
$app = new App();
$app->config(ServerConfig::from_json(json_encode(['port' => $port])));

$app->post('/sum', Calculator::add(...), body: Numbers::class);

$app->run();

// endregion
