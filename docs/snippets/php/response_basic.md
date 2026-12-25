```php
<?php

declare(strict_types=1);

require __DIR__ . '/vendor/autoload.php';

use Spikard\App;

$app = new App();

// A plain array or object is a 200 JSON response.
$app->get('/health', fn (): array => ['status' => 'ok']);

$app->post('/jobs', null, fn (): array => [
    'status_code' => 202,
    'content' => ['id' => 1],
    'headers' => ['location' => '/jobs/1'],
]);
```
