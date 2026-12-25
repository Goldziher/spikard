```php
<?php

declare(strict_types=1);

require __DIR__ . '/App.php'; // packages/php/spikard/App.php

$app = new App();

$app->get('/health', fn (): array => ['status' => 'ok']);

$app->run(); // listens on 127.0.0.1:8000
```

```bash
php -d extension=spikard_php app.php
```
