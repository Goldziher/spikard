```php
<?php

declare(strict_types=1);

require __DIR__ . '/App.php'; // packages/php/spikard/App.php

$app = new App();

// A plain array or object is a 200 JSON response.
$app->get('/health', fn (): array => ['status' => 'ok']);

$app->post('/jobs', null, fn (): array => [
    'status_code' => 202,
    'content' => ['id' => 1],
    'headers' => ['location' => '/jobs/1'],
]);
```
