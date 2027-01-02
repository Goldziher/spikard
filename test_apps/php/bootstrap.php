<?php

// Written by hand: listed in `[workspace.ownership]` in alef.toml.

declare(strict_types=1);

// Load the e2e project autoloader (PHPUnit, test helpers).
require_once __DIR__ . '/vendor/autoload.php';

// Load the PHP binding package classes via its Composer autoloader.
// The package's autoloader is separate from the e2e project's autoloader
// since the php-ext type prevents direct composer path dependency.
$pkgAutoloader = __DIR__ . '/../../packages/php/vendor/autoload.php';
if (file_exists($pkgAutoloader)) {
    require_once $pkgAutoloader;
}
// Spawn the app harness subprocess for server-pattern HTTP fixtures.
//
// The harness must be given the extension explicitly. run_tests.php runs this process
// under `-n` (no php.ini at all) plus an isolated ini, precisely so an ambient
// system-wide copy of the extension cannot win over the one under test -- which means a
// child spawned as a bare PHP_BINARY inherits no extension whatsoever and dies on the
// first `new App()` with "Class not found". run_tests.php exports the path it verified,
// so the harness loads the same file the tests do rather than re-deriving it.
$appHarnessBin = __DIR__ . '/app_harness.php';
if (file_exists($appHarnessBin)) {
    $harnessExtPath = getenv('ALEF_PHP_EXTENSION_PATH');
    $harnessCmd =
        $harnessExtPath !== false && $harnessExtPath !== ''
            ? [PHP_BINARY, '-d', 'extension=' . $harnessExtPath, $appHarnessBin]
            : [PHP_BINARY, $appHarnessBin];
    $descriptors = [0 => ['pipe', 'r'], 1 => ['pipe', 'w'], 2 => STDERR];
    $proc = proc_open($harnessCmd, $descriptors, $pipes);
    if (is_resource($proc)) {
        // Read startup line from the app harness: "Harness listening on {host}:{port}"
        $line = fgets($pipes[1]);
        if ($line !== false) {
            $line = trim($line);
            // Extract host and port to set SUT_URL.
            if (str_contains($line, 'Harness listening on')) {
                $url = 'http://127.0.0.1:8000';
                putenv('SUT_URL=' . $url);
                $_ENV['SUT_URL'] = $url;
            }
        }
        // Drain stdout in background is not possible in PHP; keep pipe open.
        register_shutdown_function(static function () use ($proc, $pipes): void {
            fclose($pipes[0]);
            fclose($pipes[1]);
            proc_close($proc);
        });
    }
}

// The tests send their requests to SUT_URL.
