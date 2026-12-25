```php
require __DIR__ . '/../vendor/autoload.php';

use Spikard\App;

final readonly class Order
{
    public function __construct(
        public string $item,
        public int $quantity,
    ) {}
}

$app = new App();

// An invalid body gets a 422 response and never reaches the handler.
$app->post('/orders', static fn(Order $order): Order => $order, body: Order::class);

$app->run();
```
