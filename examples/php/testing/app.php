<?php

declare(strict_types=1);

// An application whose handlers can be tested directly.

// region: app
require __DIR__ . '/../vendor/autoload.php';
require __DIR__ . '/Calculator.php';

use Spikard\App;

$app = new App();

$app->post('/sum', Calculator::add(...), body: Numbers::class);

$app->run();

// endregion
