<?php

// Print the statements of each PHP file named on the command line with every name, variable and string replaced by the
// kind of its token. The statements of a block are sorted, because the order of the generated classes follows names.

declare(strict_types=1);

/**
 * The statements up to the end of the block that starts at `$next`.
 *
 * @param list<PhpToken> $tokens
 *
 * @return list<string>
 */
function statements(array $tokens, int &$next): array
{
    $statements = [];
    $current = [];
    $depth = 0;
    while ($next < count($tokens)) {
        $token = $tokens[$next++];
        if ($depth === 0 && $token->text === '{') {
            $statements[] = implode(' ', $current) . ' {' . implode(' ', statements($tokens, $next)) . '}';
            $current = [];
            continue;
        }
        if ($depth === 0 && $token->text === '}') {
            break;
        }
        $current[] = $token->id < 256 ? $token->text : (string) $token->getTokenName();
        if ($token->text === '(' || $token->text === '[' || $token->is(T_ATTRIBUTE)) {
            $depth++;
        } elseif ($token->text === ')' || $token->text === ']') {
            $depth--;
        } elseif ($depth === 0 && $token->text === ';') {
            $statements[] = implode(' ', $current);
            $current = [];
        }
    }
    if ($current !== []) {
        $statements[] = implode(' ', $current);
    }
    sort($statements, SORT_STRING);

    return $statements;
}

$skeletons = [];
foreach (array_slice($argv, 1) as $path) {
    // The parser accepts declarations that only the compiler refuses, such as a class that is declared twice.
    $output = [];
    exec(escapeshellarg(PHP_BINARY) . ' -l ' . escapeshellarg($path) . ' 2>&1', $output, $status);
    if ($status !== 0) {
        throw new RuntimeException(implode("\n", $output));
    }
    $tokens = array_values(array_filter(
        PhpToken::tokenize((string) file_get_contents($path), TOKEN_PARSE),
        static fn(PhpToken $token): bool => !$token->isIgnorable(),
    ));
    $next = 0;
    $skeletons[] = statements($tokens, $next);
}
echo json_encode($skeletons, JSON_THROW_ON_ERROR);
