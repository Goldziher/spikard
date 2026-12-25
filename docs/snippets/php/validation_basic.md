```php
<?php

declare(strict_types=1);

require __DIR__ . '/vendor/autoload.php';

use Spikard\App;

final readonly class Payment
{
    public function __construct(
        public string $id,
        public float $amount,
    ) {}
}

$app = new App();

// An invalid body gets a 422 response and never reaches the handler.
$app->post('/payments', Payment::class, fn (Payment $payment): Payment => $payment);
```
