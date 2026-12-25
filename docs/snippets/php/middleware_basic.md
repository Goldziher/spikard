```php
<?php

declare(strict_types=1);

require __DIR__ . '/vendor/autoload.php';

use Spikard\App;

$app = new App();

$app->get('/reports', fn (): array => ['status' => 'ok'], [
    'requestId' => true,
    'requestTimeout' => 5,
]);
```
