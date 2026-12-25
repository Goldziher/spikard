<?php

declare(strict_types=1);

/**
 * The functions of the spikard_php extension, for static analysis only.
 *
 * alef's extension stub declares no functions. The definitions are in
 * crates/spikard-alef-ext/src/templates/php/service.rs.jinja.
 */

/** @param list<array{string, list<\Spikard\Php\RouteBuilder>, callable}> $registrations */
function app_run(array $registrations, ?string $config_json = null): void {}

/** @param list<array{string, list<\Spikard\Php\RouteBuilder>, callable}> $registrations */
function app_into_router(array $registrations, ?string $config_json = null): void {}

function app_config_json(\Spikard\Php\ServerConfig $config): string
{
    return '';
}
