<?php

declare(strict_types=1);

namespace Examples\Auth;

use Examples\Support\ExampleServer;
use Examples\Support\ExampleTestCase;
use Firebase\JWT\JWT;

final class AuthTest extends ExampleTestCase
{
    private const int TOKEN_SECONDS = 60;

    private string $jwtSecret;

    private string $apiKey;

    protected function setUp(): void
    {
        $this->jwtSecret = bin2hex(random_bytes(32));
        $this->apiKey = bin2hex(random_bytes(32));
    }

    public function test_a_valid_token_reaches_the_handler(): void
    {
        $response = $this->startApp()->request('GET', '/account', headers: self::bearer($this->jwtSecret));

        self::assertSame(200, $response->status);
        self::assertSame(['plan' => 'free'], $response->json());
    }

    public function test_a_missing_or_forged_token_is_rejected(): void
    {
        $server = $this->startApp();

        $missing = $server->request('GET', '/account');
        self::assertSame(401, $missing->status);
        self::assertSame('Missing or invalid Authorization header', $missing->json()['title']);

        $forged = $server->request('GET', '/account', headers: self::bearer(bin2hex(random_bytes(32)), 'admin'));
        self::assertSame(401, $forged->status);
        self::assertSame('JWT validation failed', $forged->json()['title']);
    }

    public function test_the_admin_route_requires_the_admin_role(): void
    {
        $server = $this->startApp();

        $denied = $server->request('GET', '/admin', headers: self::bearer($this->jwtSecret, 'member'));
        self::assertSame(403, $denied->status);
        self::assertSame('Insufficient permissions', $denied->json()['title']);

        $allowed = $server->request('GET', '/admin', headers: self::bearer($this->jwtSecret, 'admin'));
        self::assertSame(200, $allowed->status);
        self::assertSame(['users' => 3], $allowed->json());
    }

    public function test_the_report_route_requires_the_api_key(): void
    {
        $server = $this->startApp();

        $missing = $server->request('GET', '/report');
        self::assertSame(401, $missing->status);
        self::assertSame('Missing API key', $missing->json()['title']);

        $wrong = $server->request('GET', '/report', headers: ['x-api-key' => 'wrong']);
        self::assertSame(401, $wrong->status);
        self::assertSame('Invalid API key', $wrong->json()['title']);

        $response = $server->request('GET', '/report', headers: ['x-api-key' => $this->apiKey]);
        self::assertSame(200, $response->status);
        self::assertSame(['orders' => 12], $response->json());
    }

    public function test_the_app_does_not_start_without_a_secret(): void
    {
        $env = array_diff_key(getenv(), ['JWT_SECRET' => true, 'API_KEY' => true]);
        $process = proc_open(ExampleServer::command(self::appPath()), [2 => ['pipe', 'w']], $pipes, env_vars: $env);
        self::assertIsResource($process);
        $errors = stream_get_contents($pipes[2]);
        fclose($pipes[2]);

        self::assertSame(1, proc_close($process));
        self::assertStringContainsString('JWT_SECRET', $errors);
    }

    private function startApp(): ExampleServer
    {
        return $this->start(['JWT_SECRET' => $this->jwtSecret, 'API_KEY' => $this->apiKey]);
    }

    /** @return array<string, string> */
    private static function bearer(string $secret, string ...$roles): array
    {
        $claims = ['sub' => 'ada', 'exp' => time() + self::TOKEN_SECONDS, 'roles' => $roles];

        return ['authorization' => 'Bearer ' . JWT::encode($claims, $secret, 'HS256')];
    }
}
