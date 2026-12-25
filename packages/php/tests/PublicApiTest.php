<?php

declare(strict_types=1);

namespace Spikard\Tests;

use FilesystemIterator;
use InvalidArgumentException;
use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\TestCase;
use RecursiveDirectoryIterator;
use RecursiveIteratorIterator;
use ReflectionClass;
use ReflectionMethod;
use ReflectionParameter;
use Spikard\App;
use TypeError;

/**
 * Checks the names and signatures the package exports, and what a registration rejects.
 */
final class PublicApiTest extends TestCase
{
    use LocatesExtension;

    private const string SOURCES = __DIR__ . '/../src';

    private const string SNAPSHOT = __DIR__ . '/public-api.txt';

    /** Prints, as JSON, every type that the extension or a file below the first argument declares. */
    private const string DECLARED_TYPES = <<<'PHP'
        $sources = realpath($argv[1]);
        $files = new RecursiveIteratorIterator(new RecursiveDirectoryIterator($sources, FilesystemIterator::SKIP_DOTS));
        foreach ($files as $file) {
            if ($file->getExtension() === 'php') {
                require_once $file->getPathname();
            }
        }
        $names = [];
        foreach ([...get_declared_classes(), ...get_declared_interfaces(), ...get_declared_traits()] as $name) {
            $type = new ReflectionClass($name);
            if ($type->getExtensionName() === 'spikard_php' || str_starts_with((string) $type->getFileName(), $sources)) {
                $names[] = $name;
            }
        }
        echo json_encode($names, JSON_THROW_ON_ERROR);
        PHP;

    public function test_the_public_api_equals_the_committed_snapshot(): void
    {
        $api = implode("\n", array_map(self::describe(...), self::packageClasses()));

        self::assertStringEqualsFile(
            self::SNAPSHOT,
            $api,
            'A public signature changed. Update public-api.txt and list a breaking change in CHANGELOG.md.',
        );
    }

    public function test_the_package_and_the_extension_export_one_app(): void
    {
        $command = [
            PHP_BINARY,
            '-n',
            '-d',
            'extension=' . self::extension(),
            '-r',
            self::DECLARED_TYPES,
            '--',
            self::SOURCES,
        ];
        $process = proc_open($command, [1 => ['pipe', 'w'], 2 => STDERR], $pipes);
        self::assertIsResource($process);
        $output = (string) stream_get_contents($pipes[1]);
        fclose($pipes[1]);
        self::assertSame(0, proc_close($process), $output);
        $names = json_decode($output, true, 512, JSON_THROW_ON_ERROR);

        self::assertContains('Spikard\Php\RouteBuilder', $names, 'the types of the extension are not listed');
        self::assertSame([App::class], array_values(preg_grep('/(^|\\\\)App$/i', $names) ?: []));
    }

    /**
     * A route in the argument order of 0.18 must fail, not lose its handler, its body class or its options.
     *
     * @param list<mixed> $arguments
     */
    #[DataProvider('formerArguments')]
    public function test_the_former_argument_order_is_a_type_error(string $method, array $arguments): void
    {
        $app = new App();

        $this->expectException(TypeError::class);

        $app->{$method}('/orders', ...$arguments);
    }

    /** @return iterable<string, array{string, list<mixed>}> */
    public static function formerArguments(): iterable
    {
        $handler = static fn(): array => [];
        yield 'post' => ['post', [Order::class, $handler]];
        yield 'put without a body' => ['put', [null, $handler]];
        yield 'patch' => ['patch', [Order::class, $handler]];
        yield 'delete with options' => ['delete', [$handler, ['requestId' => true]]];
    }

    #[DataProvider('bodylessMethods')]
    public function test_a_body_on_a_method_without_one_is_an_error(string $method): void
    {
        $app = new App();

        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage("A {$method} route cannot declare a body: /orders");

        $app->route($method, '/orders', static fn(): array => [], self::class);
    }

    /** @return iterable<string, array{string}> */
    public static function bodylessMethods(): iterable
    {
        yield 'GET' => ['GET'];
        yield 'HEAD' => ['HEAD'];
        yield 'OPTIONS' => ['OPTIONS'];
        yield 'CONNECT' => ['CONNECT'];
        yield 'TRACE' => ['TRACE'];
    }

    public function test_an_unknown_method_is_an_error(): void
    {
        $app = new App();

        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage('Unknown HTTP method: FETCH');

        $app->route('FETCH', '/orders', static fn(): array => []);
    }

    /** @return list<class-string> */
    private static function packageClasses(): array
    {
        $sources = (string) realpath(self::SOURCES);
        $files = new RecursiveIteratorIterator(new RecursiveDirectoryIterator($sources, FilesystemIterator::SKIP_DOTS));
        $classes = [];
        foreach ($files as $file) {
            if ($file->getExtension() === 'php') {
                $relative = substr($file->getPathname(), strlen($sources) + 1, -strlen('.php'));
                $classes[] = 'Spikard\\' . str_replace(DIRECTORY_SEPARATOR, '\\', $relative);
            }
        }
        sort($classes);

        return $classes;
    }

    /** @param class-string $name */
    private static function describe(string $name): string
    {
        $class = new ReflectionClass($name);
        $lines = [($class->isFinal() ? 'final ' : '') . "class {$name}"];
        foreach ($class->getReflectionConstants() as $constant) {
            if ($constant->isPublic()) {
                $lines[] = "    const {$constant->getName()}";
            }
        }
        foreach ($class->getProperties() as $property) {
            if ($property->isPublic()) {
                $lines[] = "    {$property->getType()} \${$property->getName()}";
            }
        }
        foreach ($class->getMethods(ReflectionMethod::IS_PUBLIC) as $method) {
            $parameters = implode(', ', array_map(self::describeParameter(...), $method->getParameters()));
            $static = $method->isStatic() ? 'static ' : '';
            $result = $method->hasReturnType() ? ": {$method->getReturnType()}" : '';
            $lines[] = "    {$static}{$method->getName()}({$parameters}){$result}";
        }

        return implode("\n", $lines) . "\n";
    }

    private static function describeParameter(ReflectionParameter $parameter): string
    {
        $default = $parameter->isDefaultValueAvailable()
            ? ' = ' . json_encode($parameter->getDefaultValue(), JSON_THROW_ON_ERROR)
            : '';
        $variadic = $parameter->isVariadic() ? '...' : '';

        return "{$parameter->getType()} {$variadic}\${$parameter->getName()}{$default}";
    }
}
