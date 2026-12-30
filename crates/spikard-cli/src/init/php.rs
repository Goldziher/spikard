//! PHP Project Scaffolder
//!
//! Generates a minimal PHP project structure with Spikard integration.
//! Follows PSR-4 autoloading conventions and modern PHP 8.3+ standards.

use super::scaffolder::{BIND_ADDRESS_NOTE, ProjectScaffolder, ScaffoldedFile};
use crate::coordinates::{self, PACKAGE_VERSION};
use anyhow::Result;
use std::path::{Path, PathBuf};

/// PHP project scaffolder
pub struct PhpScaffolder;

impl ProjectScaffolder for PhpScaffolder {
    #[allow(clippy::vec_init_then_push)]
    fn scaffold(&self, _project_dir: &Path, project_name: &str) -> Result<Vec<ScaffoldedFile>> {
        let mut files = Vec::new();

        files.push(ScaffoldedFile::new(
            PathBuf::from("composer.json"),
            self.generate_composer_json(project_name),
        ));

        files.push(ScaffoldedFile::new(
            PathBuf::from("phpstan.neon"),
            self.generate_phpstan_neon(),
        ));

        files.push(ScaffoldedFile::new(
            PathBuf::from("phpunit.xml"),
            self.generate_phpunit_xml(),
        ));

        files.push(ScaffoldedFile::new(
            PathBuf::from("src/AppController.php"),
            self.generate_app_php(),
        ));

        files.push(ScaffoldedFile::new(
            PathBuf::from("bin/server.php"),
            self.generate_server_php(),
        ));

        files.push(ScaffoldedFile::new(
            PathBuf::from("tests/AppTest.php"),
            self.generate_app_test_php(),
        ));

        files.push(ScaffoldedFile::new(
            PathBuf::from(".gitignore"),
            self.generate_gitignore(),
        ));

        files.push(ScaffoldedFile::new(
            PathBuf::from("README.md"),
            self.generate_readme(project_name),
        ));

        Ok(files)
    }

    fn next_steps(&self, project_name: &str) -> Vec<String> {
        vec![
            format!("cd {project_name}"),
            "composer install".to_string(),
            "php bin/server.php".to_string(),
        ]
    }
}

impl PhpScaffolder {
    fn generate_composer_json(&self, project_name: &str) -> String {
        let spikard = coordinates::PHP.package;
        let package_name = project_name.replace('_', "-").to_lowercase();
        format!(
            r#"{{
  "name": "app/{package_name}",
  "description": "Spikard PHP application",
  "type": "project",
  "require": {{
    "php": "^8.3",
    "{spikard}": "^{PACKAGE_VERSION}"
  }},
  "require-dev": {{
    "phpunit/phpunit": "^12.5 || ^13.5",
    "phpstan/phpstan": "^2.4"
  }},
  "autoload": {{
    "psr-4": {{
      "App\\": "src/"
    }}
  }},
  "autoload-dev": {{
    "psr-4": {{
      "App\\Tests\\": "tests/"
    }}
  }},
  "license": "MIT",
  "scripts": {{
    "serve": "php bin/server.php",
    "test": "vendor/bin/phpunit --configuration phpunit.xml",
    "phpstan": "vendor/bin/phpstan analyse --configuration phpstan.neon"
  }}
}}
"#
        )
    }

    fn generate_phpstan_neon(&self) -> String {
        r"parameters:
  level: max
  paths:
    - src
    - tests
  treatPhpDocTypesAsCertain: false
  ignoreErrors:
    - identifier: missingType.iterableValue
      reportUnmatched: false
"
        .to_string()
    }

    fn generate_phpunit_xml(&self) -> String {
        r#"<?xml version="1.0" encoding="UTF-8"?>
<phpunit xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"
         xsi:noNamespaceSchemaLocation="vendor/phpunit/phpunit/phpunit.xsd"
         bootstrap="vendor/autoload.php"
         cacheDirectory=".phpunit.cache"
         colors="true">
  <testsuites>
    <testsuite name="Unit Tests">
      <directory>tests</directory>
    </testsuite>
  </testsuites>

  <source>
    <include>
      <directory suffix=".php">src</directory>
    </include>
  </source>
</phpunit>
"#
        .to_string()
    }

    fn generate_app_php(&self) -> String {
        r"<?php

declare(strict_types=1);

namespace App;

/**
 * Main application controller
 *
 * Each method is a handler that `bin/server.php` registers. The server sends the array as JSON.
 */
final class AppController
{
    /** @return array{status: string, message: string} */
    public function health(): array
    {
        return ['status' => 'healthy', 'message' => 'Server is running'];
    }

    /** @return array{message: string} */
    public function index(): array
    {
        return ['message' => 'Welcome to Spikard PHP'];
    }
}
"
        .to_string()
    }

    fn generate_server_php(&self) -> String {
        r#"<?php

declare(strict_types=1);

require_once __DIR__ . '/../vendor/autoload.php';

use App\AppController;
use Spikard\App;
use Spikard\Php\ServerConfig;

// The server accepts connections from this machine only, unless HOST names another address.
$host = getenv('HOST') ?: '127.0.0.1';
$config = ServerConfig::from_json(json_encode(['host' => $host, 'port' => 8000], JSON_THROW_ON_ERROR));
$controller = new AppController();
$app = (new App($config))
    ->get('/', $controller->index(...))
    ->get('/health', $controller->health(...));

echo "Starting server on http://{$host}:8000\n";
echo "Press Ctrl+C to stop\n\n";

$app->run();
"#
        .to_string()
    }

    fn generate_app_test_php(&self) -> String {
        r"<?php

declare(strict_types=1);

namespace App\Tests;

use App\AppController;
use PHPUnit\Framework\TestCase;

/**
 * Tests for the main application
 */
final class AppTest extends TestCase
{
    public function testHealthReportsARunningServer(): void
    {
        self::assertSame(
            ['status' => 'healthy', 'message' => 'Server is running'],
            (new AppController())->health(),
        );
    }

    public function testIndexWelcomesTheClient(): void
    {
        self::assertSame(['message' => 'Welcome to Spikard PHP'], (new AppController())->index());
    }
}
"
        .to_string()
    }

    fn generate_gitignore(&self) -> String {
        r"# Dependencies
/vendor/

# IDE
.vscode/
.idea/
*.swp
*.swo
*~

# PHP
.php-version

# Testing
.phpunit.cache/
coverage/

# Environment
.env
.env.local
.env.*.local

# OS
.DS_Store
Thumbs.db
"
        .to_string()
    }

    fn generate_readme(&self, project_name: &str) -> String {
        format!(
            r"# {project_name}

A Spikard PHP application.

## Requirements

- PHP 8.3+
- Composer
- The `spikard_php` extension
- The PHP library with the class `Spikard\App`

## Installation

Packagist serves the extension only. Install it, and add the library from the Spikard repository, as the
[installation page](https://goldziher.github.io/spikard/getting-started/installation/) shows. Then install the
other dependencies:

```bash
composer install
```

## Running the Application

```bash
php bin/server.php
```

The server will start on `http://127.0.0.1:8000`. {BIND_ADDRESS_NOTE}

## Testing

```bash
composer test
```

## Static Analysis

```bash
composer phpstan
```

## Next Steps

1. Install the extension, the library and the dependencies, as above
2. Run the server: `php bin/server.php`
3. Make requests to `http://localhost:8000/health` to verify

## Documentation

- [Spikard Documentation](https://goldziher.github.io/spikard)
- [PHP PSR Standards](https://www.php-fig.org/)
"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_php_scaffolder_generates_composer_json() {
        let scaffolder = PhpScaffolder;
        let content = scaffolder.generate_composer_json("test-app");

        assert!(content.contains("\"app/test-app\""));
        assert!(content.contains("\"php\": \"^8.3\""));
        assert!(content.contains(&format!("\"{}\": \"^{PACKAGE_VERSION}\"", coordinates::PHP.package)));
        assert!(content.contains("\"psr-4\""));
    }

    #[test]
    fn test_php_scaffolder_generates_phpstan_config() {
        let scaffolder = PhpScaffolder;
        let content = scaffolder.generate_phpstan_neon();

        assert!(content.contains("level: max"));
        assert!(content.contains("- src"));
        assert!(content.contains("- tests"));
        assert!(
            !content.contains("checkMissingIterableValueType"),
            "PHPStan 2 rejects a configuration with this parameter"
        );
    }

    #[test]
    fn test_php_scaffolder_phpunit_config_has_no_option_removed_in_phpunit_10() {
        let content = PhpScaffolder.generate_phpunit_xml();

        assert!(content.contains("<source>"));
        assert!(!content.contains("verbose="));
        assert!(!content.contains("processUncoveredFiles"));
    }

    #[test]
    fn test_php_scaffolder_generates_php_files_with_strict_types() {
        let scaffolder = PhpScaffolder;
        let app_content = scaffolder.generate_app_php();

        assert!(app_content.starts_with("<?php"));
        assert!(app_content.contains("declare(strict_types=1);"));
        assert!(app_content.contains("namespace App;"));

        let test_content = scaffolder.generate_app_test_php();
        assert!(test_content.starts_with("<?php"));
        assert!(test_content.contains("declare(strict_types=1);"));
        assert!(test_content.contains("namespace App\\Tests;"));
    }

    #[test]
    fn test_php_scaffolder_next_steps() {
        let scaffolder = PhpScaffolder;
        let steps = scaffolder.next_steps("my-project");

        assert_eq!(steps.len(), 3);
        assert!(steps[0].contains("cd my-project"));
        assert_eq!(steps[1], "composer install");
        assert_eq!(steps[2], "php bin/server.php");
    }
}
