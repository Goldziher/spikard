```php
<?php

declare(strict_types=1);

require __DIR__ . '/vendor/autoload.php';

use Spikard\App;

final readonly class User
{
    public function __construct(
        public int $id,
        public string $name,
    ) {}
}

$app = new App();

$app->get('/users/1', fn (): User => new User(1, 'Alice'));

$app->post('/users', User::class, fn (User $user): User => $user);

$app->run(); // listens on 127.0.0.1:8000
```
