<?php

declare(strict_types=1);

/**
 * Smoke server for the ergonomic PHP App.
 *
 * The first argument is a ServerConfig as JSON.
 */

require __DIR__ . '/../../../packages/php/vendor/autoload.php';

use Spikard\App;
use Spikard\Php\ServerConfig;

final readonly class CreateUser
{
    public function __construct(
        public string $name,
        public int $age,
    ) {}
}

$app = new App();
$app->config(ServerConfig::from_json($argv[1]));
$app->post('/users', CreateUser::class, static fn(CreateUser $user): CreateUser => $user);
$app->get('/throw', static fn(): never => throw new DomainException('no such user'));
$app->get('/exit', static fn(): never => exit(3));

$app->run();
