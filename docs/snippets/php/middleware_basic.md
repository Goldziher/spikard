```php
<?php

declare(strict_types=1);

require __DIR__ . '/App.php'; // packages/php/spikard/App.php

$app = new App();

$app->get('/reports', fn (): array => ['status' => 'ok'], [
    'requestId' => true,
    'requestTimeout' => 5,
]);
```
