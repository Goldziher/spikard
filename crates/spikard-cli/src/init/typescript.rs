//! TypeScript Project Scaffolder
//!
//! Generates a minimal TypeScript project structure with Spikard integration.
//! Follows modern TypeScript/Node.js conventions with strict typing and ESM module support.

use super::scaffolder::{BIND_ADDRESS_NOTE, ProjectScaffolder, ScaffoldedFile};
use crate::coordinates::{self, PACKAGE_VERSION};
use anyhow::Result;
use std::path::Path;
use std::path::PathBuf;

/// Stands for the package name in templates that contain too many braces for `format!`.
const PACKAGE_PLACEHOLDER: &str = "__SPIKARD_PACKAGE__";

/// TypeScript/Node.js project scaffolder
pub struct TypeScriptScaffolder;

impl ProjectScaffolder for TypeScriptScaffolder {
    #[allow(clippy::vec_init_then_push)]
    fn scaffold(&self, _project_dir: &Path, project_name: &str) -> Result<Vec<ScaffoldedFile>> {
        let kebab_name = project_name.replace('_', "-").to_lowercase();

        let mut files = vec![];

        files.push(ScaffoldedFile::new(
            PathBuf::from("package.json"),
            self.generate_package_json(&kebab_name),
        ));

        files.push(ScaffoldedFile::new(
            PathBuf::from("pnpm-workspace.yaml"),
            self.generate_pnpm_workspace(),
        ));

        files.push(ScaffoldedFile::new(
            PathBuf::from("tsconfig.json"),
            self.generate_tsconfig(),
        ));

        files.push(ScaffoldedFile::new(
            PathBuf::from("vitest.config.ts"),
            self.generate_vitest_config(),
        ));

        files.push(ScaffoldedFile::new(
            PathBuf::from(".gitignore"),
            self.generate_gitignore(),
        ));

        files.push(ScaffoldedFile::new(
            PathBuf::from("README.md"),
            self.generate_readme(&kebab_name),
        ));

        files.push(ScaffoldedFile::new(PathBuf::from("src/app.ts"), self.generate_app_ts()));

        files.push(ScaffoldedFile::new(
            PathBuf::from("src/server.ts"),
            self.generate_server_ts(),
        ));

        files.push(ScaffoldedFile::new(
            PathBuf::from("tests/app.spec.ts"),
            self.generate_app_spec_ts(),
        ));

        Ok(files)
    }

    fn next_steps(&self, project_name: &str) -> Vec<String> {
        let kebab_name = project_name.replace('_', "-").to_lowercase();
        vec![
            format!("cd {kebab_name}"),
            "pnpm install".to_string(),
            "pnpm dev".to_string(),
        ]
    }
}

impl TypeScriptScaffolder {
    fn generate_package_json(&self, kebab_name: &str) -> String {
        let spikard = coordinates::TYPESCRIPT.package;
        format!(
            r#"{{
	"name": "{kebab_name}",
	"version": "0.0.1",
	"packageManager": "pnpm@12.30.1",
	"type": "module",
	"description": "Spikard TypeScript application",
	"main": "dist/server.js",
	"scripts": {{
		"dev": "tsx src/server.ts",
		"start": "node dist/server.js",
		"build": "tsc",
		"test": "vitest",
		"test:run": "vitest run",
		"lint": "biome check src tests",
		"format": "biome format --write src tests"
	}},
	"dependencies": {{
		"{spikard}": "^{PACKAGE_VERSION}"
	}},
	"devDependencies": {{
		"@biomejs/biome": "^2.6.12",
		"@types/node": "^26.6.12",
		"tsx": "^4.23.16",
		"typescript": "^7.1.2",
		"vitest": "^5.1.2"
	}},
	"engines": {{
		"node": "^22.12.0 || ^24.0.0 || >=26.0.0"
	}}
}}
"#
        )
    }

    /// pnpm fails an install while a dependency has a build script nobody reviewed. tsx depends on
    /// esbuild, whose install script selects the platform binary.
    fn generate_pnpm_workspace(&self) -> String {
        "allowBuilds:\n  esbuild: true\n".to_string()
    }

    fn generate_tsconfig(&self) -> String {
        r#"{
	"compilerOptions": {
		"allowJs": true,
		"allowSyntheticDefaultImports": true,
		"alwaysStrict": true,
		"declaration": true,
		"esModuleInterop": true,
		"exactOptionalPropertyTypes": true,
		"forceConsistentCasingInFileNames": true,
		"incremental": true,
		"isolatedModules": true,
		"lib": ["ES2022"],
		"module": "ESNext",
		"moduleResolution": "bundler",
		"noEmit": false,
		"noImplicitAny": true,
		"noUncheckedIndexedAccess": true,
		"noUnusedLocals": true,
		"noUnusedParameters": true,
		"outDir": "dist",
		"removeComments": true,
		"resolveJsonModule": true,
		"rootDir": "src",
		"skipLibCheck": true,
		"strict": true,
		"strictBindCallApply": true,
		"strictFunctionTypes": true,
		"strictNullChecks": true,
		"strictPropertyInitialization": true,
		"target": "ES2022",
		"tsBuildInfoFile": "dist/tsconfig.tsbuildinfo",
		"types": ["node"]
	},
	"include": ["src/**/*.ts"],
	"exclude": ["node_modules", "dist", "tests"]
}
"#
        .to_string()
    }

    fn generate_vitest_config(&self) -> String {
        r"import { defineConfig } from 'vitest/config';

export default defineConfig({
	test: {
		environment: 'node',
		globals: true,
		coverage: {
			provider: 'v8',
			reporter: ['text', 'json', 'html'],
			exclude: [
				'node_modules/',
				'dist/',
			],
		},
	},
});
"
        .to_string()
    }

    fn generate_gitignore(&self) -> String {
        r"# Dependencies
node_modules/
package-lock.json
yarn.lock

# Build output
dist/
*.tsbuildinfo
*.js
*.mjs
*.cjs

# Testing
coverage/
.vitest/

# IDE
.vscode/
.idea/
*.swp
*.swo
*~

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

    fn generate_readme(&self, kebab_name: &str) -> String {
        format!(
            r"# {kebab_name}

A Spikard TypeScript application.

## Requirements

- Node.js 22.12+, 24 or 26+
- pnpm 12+

## Installation

```bash
pnpm install
```

## Development

Start the development server with hot reload:

```bash
pnpm dev
```

The server will start on `http://127.0.0.1:8000`. {BIND_ADDRESS_NOTE}

## Building

```bash
pnpm build
```

## Testing

Run tests:

```bash
pnpm test
```

Run tests once:

```bash
pnpm test:run
```

## Linting & Formatting

Lint the code:

```bash
pnpm lint
```

Format the code:

```bash
pnpm format
```

## Next Steps

1. Install dependencies: `pnpm install`
2. Start development: `pnpm dev`
3. Make requests to `http://localhost:8000` to verify
4. Write your handlers in `src/app.ts`
5. Add tests in `tests/`

## Documentation

- [Spikard Documentation](https://goldziher.github.io/spikard/)
- [TypeScript Handbook](https://www.typescriptlang.org/docs/)
- [Node.js API](https://nodejs.org/api/)
"
        )
    }

    fn generate_app_ts(&self) -> String {
        r"/**
 * Basic Spikard TypeScript Application
 *
 * This example demonstrates a simple HTTP server with health check
 * and echo endpoints using the Spikard Node.js bindings.
 */

import { Spikard, get, post, type HandlerFunction } from '__SPIKARD_PACKAGE__';

export const app = new Spikard();

/**
 * Root endpoint - returns welcome message
 */
const handleRoot: HandlerFunction = async () => {
	return {
		message: 'Hello from Spikard TypeScript!',
		timestamp: new Date().toISOString(),
	};
};
get('/')(handleRoot);

/**
 * Health check endpoint
 */
const handleHealth: HandlerFunction = async () => {
	return {
		status: 'healthy',
		uptime: process.uptime(),
		timestamp: new Date().toISOString(),
	};
};
get('/health')(handleHealth);

/**
 * Echo endpoint - returns request body
 */
const handleEcho: HandlerFunction = async (req) => {
	try {
		const body = req.body ? req.json() : null;
		return {
			echoed: true,
			body,
			receivedAt: new Date().toISOString(),
		};
	} catch {
		return {
			error: 'Invalid JSON in request body',
			code: 'invalid_body',
		};
	}
};
post('/echo')(handleEcho);

"
        .replace(PACKAGE_PLACEHOLDER, coordinates::TYPESCRIPT.package)
    }

    fn generate_server_ts(&self) -> String {
        r"import { app } from './app';

// The server accepts connections from this machine only, unless HOST names another address.
const host = process.env.HOST ?? '127.0.0.1';

console.log(`Starting Spikard TypeScript server on http://${host}:8000`);
console.log('Press Ctrl+C to stop\n');

app.run({ port: 8000, host });
"
        .to_string()
    }

    fn generate_app_spec_ts(&self) -> String {
        r"import { describe, expect, it } from 'vitest';
import { app } from '../src/app';

describe('Spikard App', () => {
	it('exports a configured app instance', () => {
		expect(app).toBeDefined();
		expect(typeof app.run).toBe('function');
	});
});
"
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_typescript_scaffold_creates_files() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let scaffolder = TypeScriptScaffolder;
        let files = scaffolder.scaffold(temp_dir.path(), "test_app")?;

        assert!(!files.is_empty(), "Should create multiple files");

        let file_paths: Vec<_> = files.iter().map(|f| f.path.to_string_lossy().to_string()).collect();

        assert!(file_paths.iter().any(|p| p == "package.json"));
        assert!(file_paths.iter().any(|p| p == "pnpm-workspace.yaml"));
        assert!(file_paths.iter().any(|p| p == "tsconfig.json"));
        assert!(file_paths.iter().any(|p| p == "vitest.config.ts"));
        assert!(file_paths.iter().any(|p| p == ".gitignore"));
        assert!(file_paths.iter().any(|p| p == "README.md"));
        assert!(file_paths.iter().any(|p| p == "src/app.ts"));
        assert!(file_paths.iter().any(|p| p == "tests/app.spec.ts"));

        Ok(())
    }

    #[test]
    fn test_typescript_scaffold_package_json_valid() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let scaffolder = TypeScriptScaffolder;
        let files = scaffolder.scaffold(temp_dir.path(), "my-app")?;

        let pkg_json = files
            .iter()
            .find(|f| f.path.file_name().unwrap() == "package.json")
            .unwrap();

        assert!(pkg_json.content.contains("\"type\": \"module\""));
        assert!(pkg_json.content.contains(&format!(
            "\"{}\": \"^{PACKAGE_VERSION}\"",
            coordinates::TYPESCRIPT.package
        )));
        assert!(pkg_json.content.contains("vitest"));
        assert!(pkg_json.content.contains("typescript"));

        Ok(())
    }

    /// The range is the one Vitest 5 declares, which leaves out Node.js 23 and 25.
    #[test]
    fn test_typescript_scaffold_requires_a_node_version_vitest_supports() -> Result<()> {
        let manifest: serde_json::Value = serde_json::from_str(&TypeScriptScaffolder.generate_package_json("my-app"))?;

        assert_eq!(manifest["engines"]["node"], "^22.12.0 || ^24.0.0 || >=26.0.0");
        assert!(
            TypeScriptScaffolder
                .generate_readme("my-app")
                .contains("- Node.js 22.12+, 24 or 26+\n")
        );

        Ok(())
    }

    #[test]
    fn test_typescript_scaffold_tsconfig_has_strict_mode() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let scaffolder = TypeScriptScaffolder;
        let files = scaffolder.scaffold(temp_dir.path(), "test-app")?;

        let tsconfig = files
            .iter()
            .find(|f| f.path.file_name().unwrap() == "tsconfig.json")
            .unwrap();

        assert!(tsconfig.content.contains("\"strict\": true"));
        assert!(tsconfig.content.contains("\"noImplicitAny\": true"));
        assert!(tsconfig.content.contains("\"strictNullChecks\": true"));
        assert!(tsconfig.content.contains("\"target\": \"ES2022\""));

        Ok(())
    }

    /// TypeScript 7 rejects `baseUrl`, reports TS5011 when `outDir` is set without `rootDir` and the
    /// sources are in a subdirectory, and loads no `@types` package that `types` does not name.
    ///
    /// With `rootDir` set, the incremental state file defaults to the project root. It would then
    /// survive the removal of `dist`, and the next build would emit nothing.
    #[test]
    fn test_typescript_scaffold_tsconfig_suits_typescript_7() -> Result<()> {
        let tsconfig: serde_json::Value = serde_json::from_str(&TypeScriptScaffolder.generate_tsconfig())?;
        let options = &tsconfig["compilerOptions"];

        assert_eq!(options["strict"], true);
        assert!(options.get("baseUrl").is_none());
        assert_eq!(options["rootDir"], "src");
        assert_eq!(options["outDir"], "dist");
        assert_eq!(options["tsBuildInfoFile"], "dist/tsconfig.tsbuildinfo");
        assert_eq!(options["types"], serde_json::json!(["node"]));

        Ok(())
    }

    #[test]
    fn test_typescript_scaffold_approves_the_esbuild_install_script() {
        assert_eq!(
            TypeScriptScaffolder.generate_pnpm_workspace(),
            "allowBuilds:\n  esbuild: true\n"
        );
    }

    #[test]
    fn test_typescript_next_steps() {
        let scaffolder = TypeScriptScaffolder;
        let steps = scaffolder.next_steps("my_app");

        assert!(!steps.is_empty());
        assert!(steps[0].contains("my-app"));
        assert!(steps.iter().any(|s| s.contains("pnpm install")));
        assert!(steps.iter().any(|s| s.contains("pnpm dev")));
    }

    #[test]
    #[allow(clippy::cmp_owned)]
    fn test_typescript_app_ts_has_handlers() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let scaffolder = TypeScriptScaffolder;
        let files = scaffolder.scaffold(temp_dir.path(), "test")?;

        let app_ts = files.iter().find(|f| f.path == PathBuf::from("src/app.ts")).unwrap();

        assert!(app_ts.content.contains("Spikard"));
        assert!(
            app_ts
                .content
                .contains(&format!("from '{}'", coordinates::TYPESCRIPT.package))
        );
        assert!(app_ts.content.contains("get('/')"));
        assert!(app_ts.content.contains("get('/health')"));
        assert!(app_ts.content.contains("post('/echo')"));

        Ok(())
    }
}
