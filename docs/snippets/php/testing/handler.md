```php
<?php

/** The numbers to add. */
final readonly class Numbers
{
    public function __construct(
        public int $left,
        public int $right,
    ) {}
}

final class Calculator
{
    /** @return array{sum: int} */
    public static function add(Numbers $numbers): array
    {
        return ['sum' => $numbers->left + $numbers->right];
    }
}
```
