"""Tests for what the documentation check accepts from `@spikard/node`."""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/ci/python"))

from doc_symbols import scan_typescript, typescript_exports  # noqa: E402

# `index.d.ts` declares the low-level names, and the package root does not export them.
PACKAGE = {
    "index.d.ts": (
        "export declare class App {\n}\nexport declare class RouteBuilder {\n}\n"
        "export declare class HookRegistry {\n}\nexport declare enum Method {\n}\n"
        "export interface CorsConfig {\n}\nexport declare function appRun(): void;\n"
        "export declare function serverConfigDefault(): void;\n"
    ),
    "app.d.ts": (
        'export type Method = "GET" | "POST";\n'
        "export declare class App {\n  constructor();\n  get(path: string, handler: Handler): this;\n}\n"
    ),
    "entry.mjs": (
        'import entry from "./entry.cjs";\n\nexport const App = entry.App;\n'
        "export const serverConfigDefault = entry.serverConfigDefault;\n\nexport default entry;\n"
    ),
    "entry.d.ts": (
        'export { App } from "./app";\nexport type {\n  Method,\n} from "./app";\n'
        'export {\n  serverConfigDefault,\n} from "./index";\nexport type {\n  CorsConfig,\n} from "./index";\n'
    ),
}


class TypescriptExports(unittest.TestCase):
    """The names that a TypeScript example can import."""

    def setUp(self) -> None:
        """Write a small package and read its exports."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        package = Path(directory.name) / "crates/spikard-node"
        package.mkdir(parents=True)
        for name, content in PACKAGE.items():
            (package / name).write_text(content, encoding="utf-8")
        self.exports = typescript_exports(Path(directory.name))

    def scan(self, code: str) -> list[str]:
        """Return what is wrong with a block of code."""
        return scan_typescript(code, self.exports, strict=True)

    def test_the_root_does_not_export_the_low_level_names(self) -> None:
        """The low-level service names are not exports of the package root."""
        hits = self.scan('import { App, RouteBuilder, HookRegistry, Method, appRun } from "@spikard/node";')
        expected = [f"`@spikard/node` does not export `{name}`" for name in ("HookRegistry", "RouteBuilder", "appRun")]
        assert hits == expected

    def test_the_root_exports_its_values_and_types(self) -> None:
        """Runtime values and types of the package root are known."""
        assert self.scan('import { App, CorsConfig, Method, serverConfigDefault } from "@spikard/node";') == []

    def test_a_type_of_the_root_has_no_constructor(self) -> None:
        """A name that is only a type cannot be constructed."""
        hits = self.scan('import { CorsConfig } from "@spikard/node";\nnew CorsConfig();')
        assert hits == ["`CorsConfig` is a type, not a class"]

    def test_the_service_builder_has_a_constructor(self) -> None:
        """`RouteBuilder` of the service entry takes two arguments."""
        imports = 'import { Method, RouteBuilder } from "@spikard/node/service";\n'
        assert self.scan(imports + 'new RouteBuilder(Method.Get, "/x");') == []
        assert self.scan(imports + "new RouteBuilder();") == [
            "`RouteBuilder` constructor does not take these arguments"
        ]


if __name__ == "__main__":
    unittest.main()
