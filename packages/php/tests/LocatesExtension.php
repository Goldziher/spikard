<?php

declare(strict_types=1);

namespace Spikard\Tests;

/**
 * Finds the extension under test: the one that ALEF_PHP_EXTENSION_PATH names, or else the release
 * build of crates/spikard-php.
 */
trait LocatesExtension
{
    private static function extension(): string
    {
        $configured = getenv('ALEF_PHP_EXTENSION_PATH');
        $suffix = PHP_OS_FAMILY === 'Darwin' ? 'dylib' : 'so';
        $path =
            $configured !== false && $configured !== ''
                ? $configured
                : dirname(__DIR__, 3) . "/crates/spikard-php/target/release/libspikard_php.{$suffix}";
        self::assertFileExists($path, 'build the extension, or set ALEF_PHP_EXTENSION_PATH');

        return $path;
    }
}
