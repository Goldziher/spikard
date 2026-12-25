```php
<?php

declare(strict_types=1);

require __DIR__ . '/vendor/autoload.php';

use Spikard\App;

$app = new App();

$app->get('/hello', fn (): array => ['message' => 'Hello, World!']);

$app->run(); // listens on 127.0.0.1:8000
```
