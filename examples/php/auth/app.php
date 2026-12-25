<?php

declare(strict_types=1);

// Per-route authentication with a JWT, a role and an API key.

// region: app
require __DIR__ . '/../vendor/autoload.php';

use Spikard\App;
use Spikard\Php\ApiKeyConfig;
use Spikard\Php\AuthorizationConfig;
use Spikard\Php\JwtConfig;
use Spikard\Php\ServerConfig;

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

// The secret needs at least 32 bytes.
$jwt = JwtConfig::from_json(json_encode(['key' => [
    'type' => 'secret',
    'secret' => required_env('JWT_SECRET'),
]], JSON_THROW_ON_ERROR));
$apiKey = new ApiKeyConfig(keys: [required_env('API_KEY')], headerName: 'x-api-key');
$admins = new AuthorizationConfig(
    requiredRoles: ['admin'],
    requiredScopes: [],
    requiredPermissions: [],
    requireAll: true,
);

$port = (int) (getenv('PORT') ?: 8000);
$app = new App();
$app->config(ServerConfig::from_json(json_encode(['port' => $port])));

$app->get('/account', static fn(): array => ['plan' => 'free'], ['jwtAuth' => $jwt]);
$app->get('/admin', static fn(): array => ['users' => 3], ['jwtAuth' => $jwt, 'authorization' => $admins]);
$app->get('/report', static fn(): array => ['orders' => 12], ['apiKeyAuth' => $apiKey]);

$app->run();

// endregion
