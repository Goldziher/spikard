<?php

// Print what each PHP file named on the command line declares, as PHP's own parser sees it. PHP does not expose its
// syntax tree, so the tokens are matched against the only shapes the template writes.

declare(strict_types=1);

final class Report
{
    /** @var list<string> */
    public array $declarations = [];

    /** @var list<string> */
    public array $strings = [];

    /** @var list<PhpToken> */
    private array $tokens;

    public function __construct(string $path)
    {
        // TOKEN_PARSE runs the parser too and throws a ParseError for invalid code.
        $this->tokens = array_values(array_filter(
            PhpToken::tokenize((string) file_get_contents($path), TOKEN_PARSE),
            static fn(PhpToken $token): bool => !$token->isIgnorable(),
        ));
        $this->expect(T_NAMESPACE, T_STRING, ';');
        while ($this->tokens !== []) {
            match (true) {
                $this->at(T_CLASS) => $this->type($this->property(...)),
                $this->at(T_ENUM) => $this->type($this->case(...)),
                $this->at(T_FUNCTION) => $this->function(),
                default => $this->unexpected(),
            };
        }
    }

    private function type(Closure $member): void
    {
        [, $name] = $this->expect($this->tokens[0]->id, T_STRING);
        $this->declarations[] = "type {$name}";
        if ($this->at(':')) {
            $this->expect(':', T_STRING);
        }
        $this->expect('{');
        while (!$this->at('}')) {
            $member($name);
        }
        $this->expect('}');
    }

    private function property(string $type): void
    {
        $this->expect(T_ATTRIBUTE, T_STRING, '(');
        $this->string();
        [, , , , $name] = $this->expect(')', ']', T_PUBLIC, T_STRING, T_VARIABLE);
        $this->declarations[] = "member {$type}." . substr($name, 1);
        if ($this->at('=')) {
            $this->expect('=');
            $this->string();
        }
        $this->expect(';');
    }

    private function case(string $type): void
    {
        [, $name] = $this->expect(T_CASE, T_STRING, '=');
        $this->declarations[] = "member {$type}.{$name}";
        $this->string();
        $this->expect(';');
    }

    private function function(): void
    {
        [, $name] = $this->expect(T_FUNCTION, T_STRING, '(');
        $parameters = [];
        while ($this->at(T_VARIABLE)) {
            [$parameter] = $this->expect(T_VARIABLE, ',');
            $parameters[] = substr($parameter, 1);
        }
        $this->declarations[] = "function {$name}(" . implode(', ', $parameters) . ')';
        $this->expect(')', '{', T_RETURN, '[');
        $this->string();
        while ($this->at(',')) {
            $this->expect(',');
            $this->string();
        }
        $this->expect(']', ';', '}');
    }

    private function string(): void
    {
        [$literal] = $this->expect(T_CONSTANT_ENCAPSED_STRING);
        // A constant string token cannot contain an expression, so this only undoes its escapes.
        $this->strings[] = eval("return {$literal};");
    }

    private function at(int|string $kind): bool
    {
        return $this->tokens !== [] && $this->tokens[0]->is($kind);
    }

    /**
     * Take one token of each kind and return their texts. A token of another kind is an error.
     *
     * @return list<string>
     */
    private function expect(int|string ...$kinds): array
    {
        $texts = [];
        foreach ($kinds as $kind) {
            if (!$this->at($kind)) {
                $this->unexpected();
            }
            $texts[] = array_shift($this->tokens)->text;
        }

        return $texts;
    }

    private function unexpected(): never
    {
        throw new UnexpectedToken($this->tokens === [] ? 'end of file' : (string) $this->tokens[0]->getTokenName());
    }
}

final class UnexpectedToken extends RuntimeException {}

$reports = [];
foreach (array_slice($argv, 1) as $path) {
    // The parser accepts class names that only the compiler knows to be reserved.
    exec(escapeshellarg(PHP_BINARY) . ' -l ' . escapeshellarg($path) . ' 2>&1', $output, $status);
    if ($status !== 0) {
        throw new RuntimeException(implode("\n", $output));
    }
    $reports[] = new Report($path);
}
echo json_encode($reports, JSON_THROW_ON_ERROR);
