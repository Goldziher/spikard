```php
<?php

declare(strict_types=1);

require __DIR__ . '/vendor/autoload.php';

use Spikard\App;

$app = new App();

$app->get('/health', fn (): array => ['status' => 'ok']);

$app->delete('/cache', fn (): array => ['cleared' => true]);
```
