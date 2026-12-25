<?php

declare(strict_types=1);

use PHPUnit\Framework\TestCase;

/**
 * Checks that a new project gets `Spikard\App` from Composer.
 *
 * Needs `composer` on the PATH, but no network: the project uses only the path repository.
 */
final class PackageAutoloadTest extends TestCase
{
    private const string PACKAGE = __DIR__ . '/../../../packages/php';

    private string $project = '';

    protected function setUp(): void
    {
        $this->project = sys_get_temp_dir() . '/spikard-autoload-' . bin2hex(random_bytes(8));
        mkdir($this->project);
    }

    protected function tearDown(): void
    {
        self::remove($this->project);
    }

    public function test_a_new_project_autoloads_the_app_from_a_path_repository(): void
    {
        $extension = getenv('ALEF_PHP_EXTENSION_PATH');
        self::assertIsString($extension, 'ALEF_PHP_EXTENSION_PATH must name the extension under test');
        $manifest = [
            'name' => 'example/project',
            'repositories' => [
                ['type' => 'path', 'url' => realpath(self::PACKAGE)],
                ['packagist.org' => false],
            ],
        ];
        file_put_contents($this->project . '/composer.json', json_encode($manifest, JSON_THROW_ON_ERROR));

        // Composer runs without the extension under test, so it cannot check that requirement.
        $this->runCommand([
            'composer',
            'require',
            'goldziher/spikard:@dev',
            '--no-interaction',
            '--ignore-platform-req=ext-spikard_php',
        ]);
        file_put_contents($this->project . '/app.php', <<<'PHP'
            <?php
            require __DIR__ . '/vendor/autoload.php';
            $app = new \Spikard\App();
            $app->get('/', static fn (): array => []);
            echo get_class($app);
            PHP);

        $output = $this->runCommand([PHP_BINARY, '-n', '-d', 'extension=' . $extension, 'app.php']);

        self::assertSame('Spikard\App', $output);
    }

    /** @param list<string> $command */
    private function runCommand(array $command): string
    {
        $log = $this->project . '/stderr.log';
        $process = proc_open($command, [1 => ['pipe', 'w'], 2 => ['file', $log, 'w']], $pipes, $this->project);
        self::assertIsResource($process);
        $output = (string) stream_get_contents($pipes[1]);
        fclose($pipes[1]);
        self::assertSame(0, proc_close($process), $output . file_get_contents($log));

        return $output;
    }

    /** Composer links a path repository into `vendor`, so a link is removed and never followed. */
    private static function remove(string $path): void
    {
        if (is_link($path) || is_file($path)) {
            unlink($path);
            return;
        }
        foreach (array_diff(scandir($path) ?: [], ['.', '..']) as $entry) {
            self::remove($path . '/' . $entry);
        }
        rmdir($path);
    }
}
