```php
require __DIR__ . '/../vendor/autoload.php';
require __DIR__ . '/Calculator.php';

use Spikard\App;

$app = new App();

$app->post('/sum', Numbers::class, Calculator::add(...));

$app->run();
```
