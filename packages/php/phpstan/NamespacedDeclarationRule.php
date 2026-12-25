<?php

declare(strict_types=1);

namespace Spikard\PHPStan;

use PhpParser\Node;
use PhpParser\Node\Stmt\ClassLike;
use PHPStan\Analyser\Scope;
use PHPStan\Rules\Rule;
use PHPStan\Rules\RuleErrorBuilder;

/**
 * Reports a class, interface, trait or enum in the global namespace.
 *
 * Such a name can collide with application code, and PSR-4 cannot autoload it from this package.
 *
 * @implements Rule<ClassLike>
 */
final class NamespacedDeclarationRule implements Rule
{
    public function getNodeType(): string
    {
        return ClassLike::class;
    }

    public function processNode(Node $node, Scope $scope): array
    {
        // An anonymous class has no name to collide.
        if ($node->name === null || $scope->getNamespace() !== null) {
            return [];
        }

        return [
            RuleErrorBuilder::message("{$node->name->toString()} is declared in the global namespace.")
                ->identifier('spikard.globalDeclaration')
                ->build(),
        ];
    }
}
