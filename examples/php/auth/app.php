<?php

declare(strict_types=1);

// Per-route authentication with a JWT, a role and an API key.

// region: app
require __DIR__ . '/../vendor/autoload.php';

use Spikard\App;
use Spikard\Php\ApiKeyAuthConfig;
use Spikard\Php\AuthorizationConfig;
use Spikard\Php\JwtAuthConfig;

/** Return an environment variable, or stop when it is not set. */
function required_env(string $name): string
{
    $value = getenv($name);
    if ($value === false || $value === '') {
        fwrite(STDERR, "set the {$name} environment variable\n");
        exit(1);
    }

    return $value;
}

$jwt = new JwtAuthConfig(enabled: true, algorithm: 'HS256', leeway: 0, secret: required_env('JWT_SECRET'));
$apiKey = new ApiKeyAuthConfig(enabled: true, keys: [required_env('API_KEY')], headerName: 'x-api-key');
$admins = new AuthorizationConfig(
    requiredRoles: ['admin'],
    requiredScopes: [],
    requiredPermissions: [],
    requireAll: true,
);

$app = new App();

$app->get('/account', static fn(): array => ['plan' => 'free'], ['jwtAuth' => $jwt]);
$app->get('/admin', static fn(): array => ['users' => 3], ['jwtAuth' => $jwt, 'authorization' => $admins]);
$app->get('/report', static fn(): array => ['orders' => 12], ['apiKeyAuth' => $apiKey]);

$app->run();

// endregion
