```php
require __DIR__ . '/../vendor/autoload.php';

use Spikard\App;

$app = new App();

$app->get('/hello', static fn(): array => ['message' => 'Hello, World!']);

$app->run();
```
