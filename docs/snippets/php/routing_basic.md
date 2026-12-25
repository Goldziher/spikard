```php
<?php

declare(strict_types=1);

require __DIR__ . '/App.php'; // packages/php/spikard/App.php

$app = new App();

$app->get('/health', fn (): array => ['status' => 'ok']);

$app->delete('/cache', fn (): array => ['cleared' => true]);
```
