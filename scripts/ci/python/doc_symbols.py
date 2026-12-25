"""Read what each spikard package exports, and find code that uses anything else.

Shared by `docs_snippet_check.py` and `readme_examples_check.py`. Everything here parses source
text: no package has to be built or imported. A language's exports come from the files that ship
in its package, so a renamed symbol changes the result without editing this module.

The scan is deliberately narrow. It reports imports of missing symbols, methods the application
class does not have, calls that pass arguments a method cannot take, and `:id` route paths, which
the router does not accept. It is not a compiler: a clean result does not prove that code runs.

It does not see code in a fence without a language or with a language missing from
`LANGUAGE_ALIASES`, an application object that arrives as a function argument or from a factory,
members of any other class, or (outside Python) a namespace import such as `import * as spikard`.
"""

from __future__ import annotations

import ast
import builtins
import re
from dataclasses import dataclass, field
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from pathlib import Path

VERBS = ("get", "post", "put", "patch", "delete", "head", "options")
FENCE_RE = re.compile(
    r"^(?P<indent>[ \t]*)(?P<fence>`{3,}|~{3,})[ \t]*\{?\.?(?P<lang>\w+)[^\n]*\n(?P<code>.*?)^(?P=indent)(?P=fence)",
    re.MULTILINE | re.DOTALL,
)
LANGUAGE_ALIASES = {
    "py": "python",
    "python3": "python",
    "ts": "typescript",
    "tsx": "typescript",
    "js": "typescript",
    "jsx": "typescript",
    "mjs": "typescript",
    "javascript": "typescript",
    "rb": "ruby",
    "rs": "rust",
}
OPENERS = {"(": ")", "[": "]", "{": "}"}
Arity = tuple[int, int | None]


@dataclass(frozen=True)
class Block:
    """One fenced code block, dedented, with the line its code starts on."""

    lang: str
    code: str
    line: int


@dataclass
class Exports:
    """What a package offers: symbols per import path, plus its application class."""

    modules: dict[str, set[str]] = field(default_factory=dict)
    app_methods: dict[str, Arity] = field(default_factory=dict)
    app_keywords: dict[str, set[str]] = field(default_factory=dict)
    constructors: dict[str, Arity] = field(default_factory=dict)
    type_only: set[str] = field(default_factory=set)

    def count(self) -> int:
        """Return how many symbols and methods were found, so callers can reject an empty read."""
        return sum(len(names) for names in self.modules.values()) + len(self.app_methods)


def code_blocks(text: str) -> list[Block]:
    """Return every fenced block in `text`, with common indentation removed."""
    blocks = []
    for match in FENCE_RE.finditer(text):
        indent = match["indent"]
        lines = [line.removeprefix(indent) for line in match["code"].splitlines()]
        lang = LANGUAGE_ALIASES.get(match["lang"].lower(), match["lang"].lower())
        blocks.append(Block(lang, "\n".join(lines), text.count("\n", 0, match.start("code")) + 1))
    return blocks


def split_arguments(code: str, start: int) -> list[str] | None:
    """Split the argument list that opens at `code[start]`, or return None when it never closes."""
    stack: list[str] = []
    args: list[str] = []
    current = ""
    quote = ""
    for position in range(start, len(code)):
        char = code[position]
        if quote:
            quote = "" if char == quote and code[position - 1] != "\\" else quote
        elif char in "\"'`":
            quote = char
        elif char in OPENERS:
            stack.append(OPENERS[char])
            if len(stack) == 1:
                continue
        elif stack and char == stack[-1]:
            stack.pop()
            if not stack:
                return [*args, current] if current.strip() else args
        elif char == "," and len(stack) == 1:
            args.append(current)
            current = ""
            continue
        current += char
    return None


def _bad_arity(args: list[str] | None, arity: Arity) -> bool:
    if args is None:
        return False
    low, high = arity
    return len(args) < low or (high is not None and len(args) > high)


def _app_names(code: str, constructor: str) -> str:
    """Return a pattern for `app` and every other variable that `constructor` is assigned to."""
    return "(?:" + "|".join(sorted({"app", *re.findall(rf"(\w+)(?:: *\w+)? *= *{constructor}", code)})) + ")"


def _call_hits(code: str, exports: Exports, receiver: str) -> list[str]:
    """Check every method called on the application object against the class that ships."""
    hits = []
    for match in re.finditer(receiver + r"(?P<name>[A-Za-z_]\w*[?!]?)(?P<paren>\()?", code):
        name = match["name"]
        if name not in exports.app_methods:
            hits.append(f"App has no method `{name}`")
        elif match["paren"] and _bad_arity(split_arguments(code, match.end() - 1), exports.app_methods[name]):
            hits.append(f"App `{name}` does not take these arguments")
    return hits


def _path_hits(code: str) -> list[str]:
    verbs = "|".join(VERBS)
    pattern = rf"\b(?:{verbs})(?:_decorator)?[ (]+[\"']/[^\"'\n]*/?:[A-Za-z_]\w*[^\"'\n]*[\"']"
    return ["route path uses `:name`; the router takes `{name}`"] if _colon_path(re.findall(pattern, code)) else []


def _colon_path(candidates: list[str]) -> bool:
    return any(re.search(r"/:[A-Za-z_]", candidate) for candidate in candidates)


# ---- Python ----


def _signature(node: ast.FunctionDef | ast.AsyncFunctionDef, skip: int) -> Arity:
    args = node.args
    positional = len(args.posonlyargs) + len(args.args) - skip
    return positional - len(args.defaults), None if args.vararg else positional


def _public_names(tree: ast.Module) -> set[str]:
    names = set()
    for node in tree.body:
        if isinstance(node, (ast.ClassDef, ast.FunctionDef, ast.AsyncFunctionDef)):
            names.add(node.name)
        elif isinstance(node, (ast.Import, ast.ImportFrom)):
            names |= {alias.asname or alias.name for alias in node.names}
    return names


def python_exports(root: Path) -> Exports:
    """Read `__all__`, the public submodules and the `App` class of the Python package."""
    package = root / "packages/python/spikard"
    exports = Exports()
    init = ast.parse((package / "__init__.py").read_text(encoding="utf-8"))
    exported: set[str] = set()
    for node in init.body:
        target = node.targets[0] if isinstance(node, ast.Assign) else getattr(node, "target", None)
        if isinstance(target, ast.Name) and target.id == "__all__" and isinstance(node, (ast.Assign, ast.AugAssign)):
            exported |= set(ast.literal_eval(node.value))
    exports.modules["spikard"] = exported
    for path in sorted(package.glob("[!_]*.py")):
        exports.modules[f"spikard.{path.stem}"] = _public_names(ast.parse(path.read_text(encoding="utf-8")))
    app = ast.parse((package / "app.py").read_text(encoding="utf-8"))
    for node in ast.walk(app):
        if isinstance(node, ast.ClassDef) and node.name == "App":
            for item in node.body:
                if isinstance(item, ast.FunctionDef):
                    exports.app_methods[item.name] = _signature(item, 1)
                    exports.app_keywords[item.name] = {arg.arg for arg in [*item.args.args, *item.args.kwonlyargs]}
    stubs = ast.parse((package / "_spikard.pyi").read_text(encoding="utf-8"))
    for node in stubs.body:
        if isinstance(node, ast.ClassDef) and not node.bases and node.name in exported:
            exports.constructors[node.name] = _stub_constructor(node)
    return exports


def _stub_constructor(node: ast.ClassDef) -> Arity:
    for item in node.body:
        if isinstance(item, ast.FunctionDef) and item.name == "__init__":
            return 0, None
    return 0, 0


def _python_imports(tree: ast.AST, exports: Exports) -> list[str]:
    hits = []
    for node in ast.walk(tree):
        if isinstance(node, ast.ImportFrom) and (node.module or "").split(".")[0] == "spikard":
            module = node.module or ""
            if module not in exports.modules:
                hits.append(f"no module `{module}`")
                continue
            hits += [
                f"`{module}` does not export `{alias.name}`"
                for alias in node.names
                if alias.name not in exports.modules[module] and f"{module}.{alias.name}" not in exports.modules
            ]
        elif isinstance(node, ast.Import):
            names = [alias.name for alias in node.names if alias.name.split(".")[0] == "spikard"]
            hits += [f"no module `{name}`" for name in names if name not in exports.modules]
    return hits


def _dotted(node: ast.AST) -> str:
    """Return `a.b.c` for a chain of names, or an empty string for any other expression."""
    if isinstance(node, ast.Name):
        return node.id
    owner = _dotted(node.value) if isinstance(node, ast.Attribute) else ""
    return f"{owner}.{node.attr}" if owner else ""


def _python_attributes(tree: ast.AST, exports: Exports) -> list[str]:
    """Check `spikard.<name>`, also when the module is imported under another name."""
    modules = {}
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            for alias in node.names:
                if alias.asname and alias.name in exports.modules:
                    modules[alias.asname] = alias.name
                elif alias.name.split(".")[0] == "spikard":
                    modules["spikard"] = "spikard"
    hits = []
    for node in ast.walk(tree):
        if not isinstance(node, ast.Attribute):
            continue
        root, _, rest = _dotted(node.value).partition(".")
        module = ".".join(filter(None, (modules.get(root), rest)))
        known = root in modules and module in exports.modules
        if known and node.attr not in exports.modules[module] and f"{module}.{node.attr}" not in exports.modules:
            hits.append(f"`{module}` does not export `{node.attr}`")
    return hits


def _python_apps(tree: ast.AST) -> set[str]:
    """Return `app` and every other variable assigned from `App()` or `<module>.App()`."""
    names = {"app"}
    for node in ast.walk(tree):
        if not isinstance(node, (ast.Assign, ast.AnnAssign)) or not isinstance(node.value, ast.Call):
            continue
        if _dotted(node.value.func).split(".")[-1] == "App":
            targets = node.targets if isinstance(node, ast.Assign) else [node.target]
            names |= {target.id for target in targets if isinstance(target, ast.Name)}
    return names


def _python_calls(tree: ast.AST, exports: Exports) -> list[str]:
    hits = []
    apps = _python_apps(tree)
    for node in ast.walk(tree):
        on_app = isinstance(node, ast.Attribute) and isinstance(node.value, ast.Name) and node.value.id in apps
        if on_app and node.attr not in exports.app_methods:
            hits.append(f"App has no method `{node.attr}`")
        if not isinstance(node, ast.Call):
            continue
        func = node.func
        if isinstance(func, ast.Attribute) and isinstance(func.value, ast.Name) and func.value.id in apps:
            low, high = exports.app_methods.get(func.attr, (0, None))
            extra = high is not None and len(node.args) > high
            accepted = exports.app_keywords.get(func.attr)
            keywords = accepted is not None and any(item.arg and item.arg not in accepted for item in node.keywords)
            if extra or keywords or (not node.keywords and len(node.args) < low):
                hits.append(f"App `{func.attr}` does not take these arguments")
        elif isinstance(func, ast.Name) and exports.constructors.get(func.id) == (0, 0):
            hits.append(f"`{func.id}` has no public constructor")
    return hits


def _python_free_names(tree: ast.AST) -> list[str]:
    """Return capitalised names that the block neither defines nor imports."""
    bound = set(dir(builtins))
    used = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Name):
            (used if isinstance(node.ctx, ast.Load) else bound).add(node.id)
        elif isinstance(node, (ast.ClassDef, ast.FunctionDef, ast.AsyncFunctionDef)):
            bound.add(node.name)
        elif isinstance(node, (ast.Import, ast.ImportFrom)):
            bound |= {(alias.asname or alias.name).split(".")[0] for alias in node.names}
    return sorted(name for name in used - bound if name[:1].isupper())


def scan_python(code: str, exports: Exports, *, strict: bool) -> list[str]:
    """Return what `code` uses that the Python package does not provide."""
    try:
        tree = ast.parse(code)
    except SyntaxError as error:
        return [f"does not parse: {error.msg}"] if "spikard" in code else []
    hits = _python_imports(tree, exports) + _python_attributes(tree, exports)
    hits += _python_calls(tree, exports) + _path_hits(code)
    free = _python_free_names(tree)
    if strict:
        return hits + [f"`{name}` is never defined or imported" for name in free]
    return hits + ["`Spikard` is not a class in this package"] * ("Spikard" in free)


# ---- TypeScript ----


def _parameters(signature: str) -> Arity:
    args = split_arguments(signature, 0) or []
    args = [arg for arg in args if arg.strip()]
    return sum("?" not in arg.split(":")[0] for arg in args), len(args)


def typescript_exports(root: Path) -> Exports:
    """Read the runtime exports, the declared types and the `App` class of `@spikard/node`."""
    package = root / "crates/spikard-node"
    values = set(re.findall(r"^export const (\w+)", (package / "entry.mjs").read_text(encoding="utf-8"), re.MULTILINE))
    app = (package / "app.d.ts").read_text(encoding="utf-8")
    declared = re.findall(
        r"^export (?:declare )?(interface|type|class|enum|function) (\w+)",
        (package / "index.d.ts").read_text(encoding="utf-8") + app,
        re.MULTILINE,
    )
    entry = (package / "entry.d.ts").read_text(encoding="utf-8")
    lists = re.findall(r"^export type \{([^}]*)\}", entry, re.MULTILINE)
    types = {name.strip() for names in lists for name in names.split(",") if name.strip()}
    exports = Exports(
        modules={"@spikard/node": values | types, "@spikard/node/service": {"App", "Method", "RouteBuilder"}}
    )
    exports.type_only = types - values
    # The commas of a type argument list do not separate parameters.
    body = re.sub(r"<[^<>]*>", "", app[app.index("export declare class App {") :])
    for match in re.finditer(r"^  (\w+)(?=\()", body, re.MULTILINE):
        low, high = _parameters(body[match.end() :])
        known = exports.app_methods.get(match[1], (low, high))
        exports.app_methods[match[1]] = (min(low, known[0]), max(high, known[1]))
    exports.constructors = {"App": exports.app_methods.pop("constructor")}
    exports.constructors |= {name: (0, 0) for kind, name in declared if kind == "class" and name != "App"}
    # service.d.cts declares this constructor, because index.d.ts leaves it out.
    exports.constructors["RouteBuilder"] = (2, 2)
    return exports


def scan_typescript(code: str, exports: Exports, *, strict: bool) -> list[str]:
    """Return what `code` uses that `@spikard/node` does not provide."""
    hits = _path_hits(code)
    imported: set[str] = set()
    imports = re.findall(r"import\s+(?:type\s+)?([^;]*?)\s+from\s+[\"']([^\"']+)[\"']", code)
    imports += re.findall(r"const\s+(\{[^;=]*\})\s*=\s*require\([\"']([^\"']+)[\"']\)", code)
    for names, module in imports:
        parts = {
            part.strip().removeprefix("type ").split(" as ")[0].split(":")[0].strip()
            for part in re.split(r"[{},]", names)
        }
        parts.discard("")
        imported |= {part.split(" ")[-1] for part in parts}
        if "spikard" not in module:
            continue
        if module not in exports.modules:
            hits.append(f"no package `{module}`")
        else:
            hits += [f"`{module}` does not export `{name}`" for name in sorted(parts - exports.modules[module])]
    hits += _typescript_constructors(code, exports)
    if strict:
        declared = set(re.findall(r"\b(?:class|const|let|interface|function)\s+(\w+)", code))
        free = {name for name in re.findall(r"\bnew ([A-Z]\w*)", code) if name not in imported | declared}
        hits += [f"`{name}` is never defined or imported" for name in sorted(free - JS_GLOBALS)]
    elif re.search(r"\bnew Spikard\b", code):
        hits.append("`Spikard` is not a class in this package")
    app = _app_names(code, r"new App\(")
    registers = re.search(rf"\b{app}\.(?:{'|'.join(VERBS)})\(", code)
    if registers and not re.search(r"\bcontent\b", code):
        hits.append("handler returns no `content`, so the response body is empty")
    return hits + _call_hits(code, exports, rf"(?<![\w.]){app}\.")


JS_GLOBALS = {"Array", "Date", "Error", "Map", "Promise", "RegExp", "Request", "Response", "Set", "URL"}


def _typescript_constructors(code: str, exports: Exports) -> list[str]:
    hits = []
    for match in re.finditer(r"\bnew ([A-Z]\w*)(?=\()", code):
        name = match[1]
        if name in exports.type_only - JS_GLOBALS:
            hits.append(f"`{name}` is a type, not a class")
        elif name in exports.constructors and _bad_arity(
            split_arguments(code, match.end()), exports.constructors[name]
        ):
            hits.append(f"`{name}` constructor does not take these arguments")
    return hits


# ---- Ruby ----


def _ruby_arity(parameters: str) -> Arity:
    names = [part.strip() for part in parameters.strip("()").split(",") if part.strip()]
    names = [name for name in names if not name.startswith("&")]
    positional = [name for name in names if not re.match(r"\w+:", name)]
    return sum("=" not in name for name in positional), len(names)


def ruby_exports(root: Path) -> Exports:
    """Read the constants declared in the gem's signatures and library, and its `App` class."""
    package = root / "packages/ruby"
    constants = set()
    sources = [package / "sig/types.rbs", *sorted((package / "lib").rglob("*.rb"))]
    for path in sources:
        constants |= set(re.findall(r"^\s*(?:class|module) ([A-Z]\w*)", path.read_text(encoding="utf-8"), re.MULTILINE))
    exports = Exports(modules={"spikard": constants})
    for name in ("service.rb", "app.rb"):
        public = (package / "lib/spikard" / name).read_text(encoding="utf-8").split("\n    private\n")[0]
        for method, parameters in re.findall(r"^    def (\w+)(\([^)]*\))?", public, re.MULTILINE):
            exports.app_methods[method] = _ruby_arity(parameters)
    exports.constructors = {"App": exports.app_methods.pop("initialize")}
    signatures = (package / "sig/types.rbs").read_text(encoding="utf-8")
    for name, body in re.findall(r"^  class (\w+)\n(.*?)^  end", signatures, re.MULTILINE | re.DOTALL):
        if name != "App" and "def initialize" not in body and "def self." not in body:
            exports.constructors[name] = (0, 0)
    return exports


def scan_ruby(code: str, exports: Exports, *, strict: bool) -> list[str]:
    """Return what `code` uses that the gem does not provide."""
    del strict
    app = _app_names(code, r"Spikard::App\.new\b")
    known = exports.modules["spikard"]
    hits = [
        f"no constant `Spikard::{name}`" for name in re.findall(r"\bSpikard::([A-Z]\w*)", code) if name not in known
    ]
    hits += [f"no file `{path}` to require" for path in re.findall(r"require [\"'](spikard/\w+)[\"']", code)]
    for match in re.finditer(r"\bSpikard::(\w+)\.new(?=\()", code):
        arity = exports.constructors.get(match[1])
        args = split_arguments(code, match.end())
        if arity and (_bad_arity(args, arity) or (match[1] == "App" and re.match(r"\s*\w+:", (args or [""])[0]))):
            hits.append(f"`Spikard::{match[1]}.new` does not take these arguments")
    verbs = "|".join(VERBS)
    for call, params in re.findall(rf"\b{app}\.(?:{verbs})\b([^\n]*?)(?:do|\{{) *\|([^|]*)\|", code):
        positional = [name for name in params.split(",") if name.strip() and ":" not in name]
        if len(positional) > ("body:" in call):
            hits.append("handler block takes positional parameters; only a `body:` route passes one")
    return hits + _call_hits(code, exports, rf"(?<![\w.]){app}\.") + _path_hits(code)


# ---- PHP ----


def _php_arity(parameters: str) -> Arity:
    args = [part for part in parameters.split(",") if part.strip()]
    return sum("=" not in part for part in args), len(args)


def php_exports(root: Path) -> Exports:
    """Read the stub classes of the extension and the `App` class of the PHP package."""
    stubs = (root / "crates/spikard-php/stubs/spikard_php_extension.php").read_text(encoding="utf-8")
    classes = {rf"Spikard\Php\{name}" for name in re.findall(r"^\s*(?:final )?class (\w+)", stubs, re.MULTILINE)}
    app = (root / "packages/php/src/App.php").read_text(encoding="utf-8")
    exports = Exports(modules={"spikard": classes | {r"Spikard\App"}})
    for name, parameters in re.findall(r"public (?:static )?function (\w+)\(([^)]*)\)", app):
        exports.app_methods[name] = _php_arity(parameters)
    exports.constructors = {"App": exports.app_methods.pop("__construct")}
    return exports


def scan_php(code: str, exports: Exports, *, strict: bool) -> list[str]:
    """Return what `code` uses that the PHP package does not provide."""
    app = _app_names(code, r"new (?:\\?Spikard\\)?App\b")
    known = exports.modules["spikard"]
    used = {name.removeprefix("\\") for name in re.findall(r"\\?\bSpikard(?:\\\w+)+", code)}
    hits = [f"no class `{name}`" for name in sorted(used - known)]
    for match in re.finditer(r"\bnew (?:\\?Spikard\\)?App(?=\()", code):
        if _bad_arity(split_arguments(code, match.end()), exports.constructors["App"]):
            hits.append("`App` constructor does not take these arguments")
    if strict:
        declared = set(re.findall(r"\bclass (\w+)", code))
        declared |= {name.split("\\")[-1] for name in re.findall(r"^use ([\w\\]+)", code, re.MULTILINE)}
        free = set(re.findall(r"(?<![\w\\])(?:new )?([A-Z]\w*)(?=\(|::)", code)) - declared
        hits += [f"`{name}` is never defined or imported" for name in sorted(free)]
    return hits + _call_hits(code, exports, rf"\${app}->") + _path_hits(code)


# ---- Rust ----

RUST_CRATES = {"spikard": "spikard", "spikard_http": "spikard-http", "spikard_graphql": "spikard-graphql"}


def _rust_public(path: Path) -> set[str]:
    text = path.read_text(encoding="utf-8")
    text = re.sub(r"//[^\n]*", "", text)
    names = set(re.findall(r"^pub (?:async |const )*(?:struct|fn|trait|enum|mod|type|const) (\w+)", text, re.MULTILINE))
    names |= set(re.findall(r"http_method!\(\s*(\w+)", text))
    for clause in re.findall(r"^pub use ([^;]+);", text, re.MULTILINE):
        names |= {leaf.split("::")[-1] for leaf in _rust_leaves(clause)}
    return names


def _rust_leaves(clause: str) -> list[str]:
    """Expand `a::{b, c::{d}}` into `a::b` and `a::c::d`."""
    clause = clause.strip()
    head, brace, _ = clause.partition("{")
    if not brace:
        return [clause.split(" as ")[-1].strip()]
    parts = split_arguments(clause, len(head)) or []
    return [head + leaf for part in parts if part.strip() for leaf in _rust_leaves(part)]


def rust_exports(root: Path) -> Exports:
    """Read the public items of the Rust crates the docs import, one module level deep."""
    exports = Exports()
    for crate, folder in RUST_CRATES.items():
        source = root / "crates" / folder / "src"
        exports.modules[crate] = _rust_public(source / "lib.rs")
        for module in exports.modules[crate]:
            files = [path for path in (source / f"{module}.rs", source / module / "mod.rs") if path.is_file()]
            if files:
                exports.modules[f"{crate}::{module}"] = _rust_public(files[0])
    text = (root / "crates/spikard/src/lib.rs").read_text(encoding="utf-8")
    body = text[text.index("impl App {") : text.index("impl Default for App")]
    exports.app_methods = dict.fromkeys(re.findall(r"^    pub (?:async )?fn (\w+)", body, re.MULTILINE), (0, None))
    return exports


def scan_rust(code: str, exports: Exports, *, strict: bool) -> list[str]:
    """Return what `code` uses that the Rust crates do not provide."""
    hits = _path_hits(code)
    crates = "|".join(RUST_CRATES)
    imported = set()
    for clause in re.findall(rf"^\s*use ((?:{crates})::[^;]+);", code, re.MULTILINE):
        for leaf in _rust_leaves(clause):
            module, _, name = leaf.rpartition("::")
            imported.add(name)
            if name not in exports.modules.get(module, set()) and leaf not in exports.modules:
                hits.append(f"no item `{leaf}`")
    hits += [
        f"no function `App::{name}`" for name in re.findall(r"\bApp::(\w+)", code) if name not in exports.app_methods
    ]
    uses_context = re.search(r"\bctx: Context\b", code)
    if strict and uses_context and "Context" not in imported:
        hits.append("`Context` is never defined or imported")
    app = _app_names(code, r"App::new\(")
    return hits + _call_hits(code, exports, rf"(?<![\w.]){app}\.")


LANGUAGES = {
    "python": (python_exports, scan_python),
    "typescript": (typescript_exports, scan_typescript),
    "ruby": (ruby_exports, scan_ruby),
    "php": (php_exports, scan_php),
    "rust": (rust_exports, scan_rust),
}
