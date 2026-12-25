<?php

// Send the messages of the second argument to the project in the first one, and print the answers.

declare(strict_types=1);

use JsonRpc\ApiHandlers;
use JsonRpc\Handlers;
use JsonRpc\JsonRpcError;
use JsonRpc\Routes;

[, $project, $messages, $mode] = $argv;
require $project . '/api/Handlers.php';
ini_set('error_log', '/dev/null');

$handlers = new ApiHandlers();
if ($mode === 'implemented') {
    $handlers = new class implements Handlers {
        public function ping(array $params): mixed
        {
            return 'pong';
        }

        public function repeat(array $params): mixed
        {
            return $params['text'];
        }

        public function deny(array $params): mixed
        {
            throw new JsonRpcError(-32001, 'Denied', ['reason' => 'test']);
        }

        public function crash(array $params): mixed
        {
            throw new \RuntimeException('a secret');
        }

        public function note(array $params): void {}
    };
}

$answers = [];
foreach (json_decode($messages, true) as $message) {
    $answers[] = Routes::dispatch($handlers, $message) ?? ['status' => 204];
}
echo json_encode($answers);
