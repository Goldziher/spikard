<?php

declare(strict_types=1);

namespace Examples\Support;

/**
 * An HTTP response of an example.
 */
final readonly class Response
{
    public function __construct(
        public int $status,
        public string $contentType,
        public string $body,
    ) {}

    /** @return array<string, mixed> */
    public function json(): array
    {
        return json_decode($this->body, true, flags: JSON_THROW_ON_ERROR);
    }
}
