"""Read the application API of each binding from the files its package ships.

`docs_reference.py` writes the App section of each API reference from it. Everything here parses source text: no
package has to be built or imported. The scan relies on the formatting that `poly fmt` and the generators keep: a type
starts at its own indentation, its members one level deeper.
"""

from __future__ import annotations

import ast
import re
import textwrap
from dataclasses import dataclass, field
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from pathlib import Path

VERBS = ("get", "post", "put", "patch", "delete", "head", "options", "connect", "trace")
# A page without one of these does not say how to start the server. ~keep
STARTERS = ("run", "start", "serve")


class SurfaceError(Exception):
    """A package does not have the form this module reads."""


@dataclass(frozen=True)
class Overload:
    """One declaration of a function, with its documentation as Markdown."""

    signature: str
    text: str


@dataclass
class Entry:
    """A public function of the application API, with every overload."""

    name: str
    overloads: list[Overload] = field(default_factory=list)


@dataclass
class TypeEntry:
    """A type of the application API, or an alias such as the type of a handler."""

    name: str
    text: str
    signature: str = ""
    entries: list[Entry] = field(default_factory=list)


@dataclass(frozen=True)
class Language:
    """Where the application API of a binding is, and how to read it."""

    slug: str
    title: str
    fence: str
    files: str
    types: tuple[str, ...]
    # The first group is the source of the declaration of a type; `{name}` is the name. ~keep
    type_pattern: str = ""
    member_pattern: str = ""
    # What follows a signature, outside brackets. ~keep
    end: str = r"\s*\{"
    # The declarations a section must describe besides the types. It also describes each other declaration of
    # `alias_pattern` that a signature names. ~keep
    aliases: tuple[str, ...] = ()
    alias_pattern: str = ""
    handler: str = ""
    # Whether docs/snippets/<slug>/hello-world/app.md holds a complete program. ~keep
    example: bool = True


LANGUAGES = (
    Language(
        slug="python",
        title="Python",
        fence="python",
        files="packages/python/spikard/app.py",
        types=("App",),
        handler=(
            "A handler is a function, synchronous or `async`. Its annotated parameters are bound from the request, "
            "and its return value becomes the response."
        ),
    ),
    Language(
        slug="typescript",
        title="TypeScript",
        fence="typescript",
        files="crates/spikard-node/app.d.ts",
        types=("App",),
        type_pattern=r"^export declare class {name}\b.*$",
        member_pattern=r"^  (?!private |protected )(?:static )?(?P<name>\w+)(?:<[^(]*>)?\(",
        end=";",
        aliases=("Handler",),
        alias_pattern=r"^export (?:type|interface) {name}\b",
    ),
    Language(
        slug="ruby",
        title="Ruby",
        fence="ruby",
        files="packages/ruby/lib/spikard/app.rb",
        types=("App",),
        type_pattern=r"^  class {name}\b.*$",
        member_pattern=r"^    def (?P<name>(?:self\.)?\w+[?!]?)",
        end=r"\n",
        handler=(
            "A handler is a block. The class given as `body:` types its first argument, its keyword parameters are "
            "read from the path, the query, the headers and the cookies, and its return value becomes the response."
        ),
    ),
    Language(
        slug="php",
        title="PHP",
        fence="php",
        files="packages/php/src/App.php",
        types=("App",),
        type_pattern=r"^(?:final )?class {name}\b.*$",
        member_pattern=r"^    public (?:static )?function (?P<name>\w+)\(",
        handler=(
            "A handler is a callable. A route with a DTO class passes it an instance of that class, and its return "
            "value becomes the response."
        ),
    ),
    Language(
        slug="elixir",
        title="Elixir",
        fence="elixir",
        files="packages/elixir/lib/spikard/app.ex",
        types=("Spikard.App",),
        aliases=("handler", "response", "config"),
    ),
    Language(
        slug="go",
        title="Go",
        fence="go",
        files="packages/go/*.go",
        types=("TypedApp", "App", "Server"),
        type_pattern=r"^type {name} struct \{{$",
        member_pattern=r"^func (?:\(\w+ \*?{name}\) (?P<name>[A-Z]\w*)|(?P<new>New{name}))\(",
        end=r"\s*\{\s*\n",
        aliases=("TypedHandler", "RouteOption"),
        alias_pattern=r"^type {name} func\(",
    ),
    Language(
        slug="java",
        title="Java",
        fence="java",
        files="packages/java/src/main/java/dev/spikard/*.java",
        types=("App", "Server"),
        type_pattern=r"^public (?:final )?class {name}\b.*$",
        member_pattern=r"^    public [^=;{{(]*?\b(?P<name>\w+)\(",
        aliases=("Callable",),
        alias_pattern=r"^public interface {name}\b",
    ),
    Language(
        slug="kotlin",
        title="Kotlin",
        fence="kotlin",
        files="packages/kotlin/src/main/kotlin/**/*.kt",
        types=("App", "Routes"),
        type_pattern=r"^(?:public )?class {name}\b.*$",
        member_pattern=(
            r"^    (?!private |internal |protected )(?:(?:public |override |suspend )*fun (?P<name>\w+)"
            r"|(?:public )?(?P<new>constructor))\("
        ),
        end=r"\s*(?:\{|=\s|\n|:\s*this\()",
        aliases=("RouteHandler", "RouteOptions"),
        alias_pattern=r"^public typealias {name}\b",
        example=False,
    ),
    Language(
        slug="csharp",
        title="C#",
        fence="csharp",
        files="packages/csharp/src/Spikard/**/*.cs",
        types=("App",),
        type_pattern=r"^public (?:sealed )?class {name}\b.*$",
        member_pattern=r"^    public [^=;{{(]*?\b(?P<name>\w+)\(",
        end=r"\s*(?:\{|=>)",
    ),
    Language(
        slug="c",
        title="C",
        fence="c",
        files="crates/spikard-ffi/include/spikard.h",
        types=("App",),
        member_pattern=r"^[A-Za-z_][\w *]*?\b(?P<name>spikard_(?:app|server)_(?!config_|info_)\w+)\(",
        end=";",
        example=False,
    ),
)

OPEN, CLOSE = "([{", ")]}"
NO_FUNCTION = re.compile(r"\b(?:class|record|struct|interface|enum|delegate)\b")
COMMENT = re.compile(r"///?|\*/|/\*\*?|\*(?!/)|#")
SPAN = re.compile(r"(`[^`]*`)")
TAG = re.compile(r"^@(\w+)[ \t]*", re.MULTILINE)
BRACED = r"((?:[^{}]|\{[^{}]*\})*)"


def until(text: str, start: int, end: str) -> str:
    """The text from `start` to the first match of `end` outside brackets."""
    stop = re.compile(end)
    depth = 0
    for position in range(start, len(text)):
        if depth == 0 and stop.match(text, position):
            return text[start:position]
        if text[position] in OPEN:
            depth += 1
        elif text[position] in CLOSE:
            depth -= 1
    raise SurfaceError(f"no end of the declaration {text[start : start + 60]!r}")


def signature(text: str, start: int, end: str) -> str:
    """The declaration at `start`, without its indentation and without modifiers that no caller sees."""
    source = until(text, start, end)
    indent = len(source) - len(source.lstrip(" "))
    lines = [line[indent:] if not line[:indent].strip() else line for line in source.splitlines()]
    return re.sub(r"\b(?:synchronized|unsafe) |(?<=^public )async ", "", "\n".join(lines)).rstrip()


def comment_above(text: str, start: int) -> str:
    """The comment that ends on the line above `start`. Annotations between the two do not count."""
    lines = text[:start].splitlines()
    while lines and re.match(r"\s*[@\[]", lines[-1]):
        lines.pop()
    found: list[str] = []
    if lines and lines[-1].rstrip().endswith("*/"):
        while lines and not (found and found[-1].lstrip().startswith("/*")):
            found.append(lines.pop())
    else:
        while lines and re.match(r"\s*(?://|#)", lines[-1]):
            found.append(lines.pop())
    return "\n".join(uncomment(line) for line in reversed(found)).strip("\n")


def uncomment(line: str) -> str:
    """The text of one comment line, with the indentation after the marker less one space."""
    text = line.lstrip()
    if marker := COMMENT.match(text):
        text = text[marker.end() :]
    return text.rstrip().removesuffix("*/").rstrip().removeprefix(" ")


def xml_text(text: str) -> str:
    """Turn a C# XML comment into text with tags."""
    if "<" not in text:
        return text
    text = re.sub(r"<inheritdoc[^>]*/>", "", text)
    text = re.sub(r'<(?:see|seealso) (?:cref|langword)="(?:\w:)?([^"]*)"\s*/>', r"`\1`", text)
    text = re.sub(r'<(?:paramref|typeparamref) name="([^"]*)"\s*/>', r"`\1`", text)
    text = re.sub(r"<c>(.*?)</c>", r"`\1`", text, flags=re.DOTALL)
    text = re.sub(r'<param name="([^"]*)">\s*', r"\n@param \1 ", text)
    text = re.sub(r'<exception cref="([^"]*)">\s*', r"\n@throws \1 ", text)
    text = re.sub(r"<returns>\s*", "\n@return ", text)
    return re.sub(r"</?(?:summary|remarks|param|exception|returns|para)>", "\n", text)


def markdown(comment: str, fence: str) -> str:
    """Turn a documentation comment of any of the languages into Markdown."""
    text = re.split(r"^Example::", comment, maxsplit=1, flags=re.MULTILINE)[0]
    if fence == "csharp":
        text = xml_text(text)
    # Java and Kotlin references. ~keep
    text = re.sub(rf"\{{@(?:code|literal|link|linkplain)\s+#?{BRACED}\}}", r"`\1`", text)
    text = re.sub(r"<p>\s*", "", text)
    if fence in {"kotlin", "go"}:
        text = re.sub(r"(?<![\w\])])\[([A-Za-z][\w.]*)\](?![(\[])", r"`\1`", text)
    if fence == "ruby":
        text = re.sub(r"(?<![\w+])\+#?(\S(?:[^+\n]*\S)?)\+(?![\w+])", r"`\1`", text)
    if fence == "go":
        text = re.sub(r"(?<![\w*`])\*([A-Z]\w*)", r"`*\1`", text)
    if fence == "python":
        text = text.replace("``", "`")
    parts = TAG.split(text)
    blocks = [prose(parts[0], fence)]
    parameters = []
    for tag, value in zip(parts[1::2], parts[2::2], strict=True):
        body = " ".join(value.split())
        if tag == "param" and body:
            parameters.append(parameter(body))
        elif tag in {"return", "returns"} and body:
            blocks.append(f"**Returns:** {escape(body)}")
        elif tag == "throws" and body:
            name, _, reason = body.partition(" ")
            blocks.append(f"**Throws:** `{name}` {escape(reason)}".rstrip())
    if parameters:
        blocks.insert(1, "**Parameters:**\n\n" + "\n".join(parameters))
    return "\n\n".join(block for block in blocks if block)


def parameter(body: str) -> str:
    """Render the text of a @param tag. PHP puts the type first and marks the name with a dollar sign."""
    if php := re.match(r"(?P<type>.*?)\s*(?P<name>\$\w+)\s*(?P<text>.*)$", body):
        name, reason = f"`{php['name']}` (`{php['type']}`)", php["text"]
    else:
        word, _, reason = body.partition(" ")
        name = f"`{word}`"
    return f"- {name}: {escape(reason)}" if reason else f"- {name}"


def prose(text: str, fence: str) -> str:
    """Render the description: headings of Rust documentation become labels, indented code becomes a block."""
    lines: list[str] = []
    code: list[str] = []
    fence_open = False
    for line in [*text.strip("\n").splitlines(), ""]:
        if line.startswith("```") or fence_open:
            fence_open ^= line.startswith("```")
            lines.append(line)
            continue
        previous = next((entry for entry in reversed(lines) if entry), "")
        indented = line.startswith("  ") and bool(line.strip())
        # ExDoc reads Markdown, where four spaces after an empty line start a block of code. ~keep
        block = fence == "elixir" and line.startswith("    ") and bool(lines) and not lines[-1]
        if indented and (code or block or (previous.endswith(":") and not previous.startswith("-"))):
            code.append(line)
            continue
        if code:
            lines += ["", f"```{fence}", *textwrap.dedent("\n".join(code)).splitlines(), "```", ""]
            code = []
        if heading := re.match(r"#+ (.+)$", line):
            lines += ["", f"**{heading[1]}:**", ""]
            continue
        if line.startswith("- ") and lines and lines[-1] and not re.match(r"- |  ", lines[-1]):
            lines.append("")
        if lines and re.match(r"- |  ", lines[-1]) and line and not re.match(r"- |  ", line):
            lines.append("")
        lines.append(line if indented else line.strip())
    kept = "\n".join(lines).strip("\n")
    chunks = re.split(r"(^```.*?^```$)", kept, flags=re.DOTALL | re.MULTILINE)
    kept = "".join(chunk if chunk.startswith("```") else escape(chunk) for chunk in chunks)
    return re.sub(r"\n{3,}", "\n\n", kept)


def escape(text: str) -> str:
    """Keep text outside code spans from being read as HTML."""
    return "".join(part if part.startswith("`") else part.replace("<", "&lt;") for part in SPAN.split(text))


def add(entries: list[Entry], name: str, overload: Overload) -> None:
    """Add an overload to the entry of its function."""
    for entry in entries:
        if entry.name == name:
            if overload not in entry.overloads:
                entry.overloads.append(overload)
            return
    entries.append(Entry(name, [overload]))


def body_of(text: str, declaration: re.Match[str]) -> tuple[int, int]:
    """The offsets of the body of a type: up to the line that closes it at the indentation of its declaration."""
    line = declaration[0]
    indent = re.escape(line[: len(line) - len(line.lstrip(" "))])
    if closing := re.compile(rf"^{indent}(?:\}}|end)$", re.MULTILINE).search(text, declaration.end()):
        return declaration.end(), closing.start()
    raise SurfaceError(f"no end of {line.strip()!r}")


def members(language: Language, name: str, text: str, start: int, stop: int) -> list[Entry]:
    """The public functions of the type `name` between two offsets."""
    entries: list[Entry] = []
    pattern = re.compile(language.member_pattern.replace("{name}", name).replace("{{", "{"), re.MULTILINE)
    for match in pattern.finditer(text, start, stop):
        if NO_FUNCTION.search(match[0]):
            continue
        found = match.groupdict()
        function = found["name"]
        source = signature(text, match.start(), language.end)
        if function in {None, name, "constructor", "__construct"}:
            label = f"{found.get('new')}()" if language.slug == "go" else f"{name}()"
        elif function == "initialize":
            label = f"{name}.new()"
        else:
            label = f"{function}()" if language.slug == "c" else f"{name}.{function.removeprefix('self.')}()"
        comment = comment_above(text, match.start())
        add(entries, label, Overload(source, markdown(comment, language.fence)))
    return entries


def declares(language: Language, name: str, texts: dict[Path, str]) -> list[tuple[Path, re.Match[str]]]:
    """The declarations of the type `name`, with their files."""
    pattern = re.compile(language.type_pattern.format(name=name), re.MULTILINE)
    return [(path, match) for path, text in texts.items() if (match := pattern.search(text))]


def read_type(language: Language, name: str, texts: dict[Path, str]) -> TypeEntry | None:
    """Read a type from the one file that declares it, or return None when no file does."""
    found = declares(language, name, texts)
    extensions = read_extensions(language, name, texts)
    if not found:
        return TypeEntry(name, "", entries=extensions) if extensions else None
    if len(found) > 1:
        raise SurfaceError(f"{name} is declared in {' and '.join(str(path) for path, _ in found)}")
    path, declaration = found[0]
    text = texts[path]
    start, stop = body_of(text, declaration)
    if language.slug == "go":
        # Methods stand outside the type, in any file of the package. ~keep
        entries = [entry for source in texts.values() for entry in members(language, name, source, 0, len(source))]
    else:
        if private := re.compile(r"^    private$", re.MULTILINE).search(text, start, stop):
            stop = private.start()
        entries = members(language, name, text, start, stop)
    return TypeEntry(
        name, markdown(comment_above(text, declaration.start()), language.fence), entries=entries + extensions
    )


def read_extensions(language: Language, name: str, texts: dict[Path, str]) -> list[Entry]:
    """Read the public Kotlin extension functions of a type."""
    entries: list[Entry] = []
    if language.slug == "kotlin":
        pattern = re.compile(rf"^(?:public )?(?:suspend )?fun {name}\.(\w+)\(", re.MULTILINE)
        for text in texts.values():
            for match in pattern.finditer(text):
                comment = markdown(comment_above(text, match.start()), language.fence)
                add(entries, f"{name}.{match[1]}()", Overload(signature(text, match.start(), language.end), comment))
    return entries


def read_alias(language: Language, name: str, texts: dict[Path, str]) -> TypeEntry | None:
    """Read the declaration of a type that signatures name, such as the type of a handler."""
    pattern = re.compile(language.alias_pattern.format(name=name), re.MULTILINE)
    for text in texts.values():
        if match := pattern.search(text):
            comment = markdown(comment_above(text, match.start()), language.fence)
            if language.slug == "java":
                method = re.compile(r"^    (?!\*|/|@)\w.*;$", re.MULTILINE).search(text, match.end())
                source = signature(text, method.start(), ";") if method else ""
            else:
                source = signature(text, match.start(), ";" if match[0].startswith("export type") else r"\n")
            if language.slug == "go":
                source = "\n\n".join([source, *makers(language, name, texts)])
            return TypeEntry(name, comment, source)
    return None


def makers(language: Language, name: str, texts: dict[Path, str]) -> list[str]:
    """The Go functions that return the type `name`, each with its comment."""
    pattern = re.compile(rf"^((?://[^\n]*\n)*)func [A-Z]\w*\([^\n]*\) {name} \{{$", re.MULTILINE)
    return [
        match[1] + signature(text, match.end(1), language.end)
        for text in texts.values()
        for match in pattern.finditer(text)
    ]


def named(language: Language, name: str, entries: list[TypeEntry]) -> bool:
    """Whether a signature of the entries names the type `name`."""
    pattern = re.compile(rf"(?<![\w.:]){name}\(\)" if language.slug == "elixir" else rf"\b{name}\b")
    signatures = [entry.signature for entry in entries]
    signatures += [overload.signature for kind in entries for entry in kind.entries for overload in entry.overloads]
    return any(pattern.search(re.sub(r"/\*.*?\*/", "", source, flags=re.DOTALL)) for source in signatures)


def follow(
    language: Language, required: tuple[str, ...], types: list[TypeEntry], declared: dict[str, TypeEntry]
) -> list[TypeEntry]:
    """The required aliases, then every other declaration that a signature of the section names."""
    if missing := [name for name in required if name not in declared]:
        raise SurfaceError(f"no declaration of {', '.join(missing)}")
    found = [declared[name] for name in required]
    rest = [alias for name, alias in declared.items() if name not in required]
    while reached := [alias for alias in rest if named(language, alias.name, types + found)]:
        found += reached
        rest = [alias for alias in rest if alias not in reached]
    return found


def read_types(language: Language, texts: dict[Path, str]) -> list[TypeEntry]:
    """Read the types of a binding. The first must exist, and so must each other one that a signature names."""
    found = {name: read_type(language, name, texts) for name in language.types}
    types = [entry for entry in found.values() if entry]
    for name, entry in found.items():
        if entry is None and (name == language.types[0] or named(language, name, types)):
            raise SurfaceError(f"no declaration of {name}")
    return types


def read_aliases(language: Language, texts: dict[Path, str]) -> dict[str, TypeEntry]:
    """Read every declaration of the package that has the form of an alias."""
    if not language.alias_pattern:
        return {}
    pattern = re.compile(language.alias_pattern.format(name=r"(\w+)"), re.MULTILINE)
    names = dict.fromkeys(match[1] for text in texts.values() for match in pattern.finditer(text))
    return {name: found for name in names if (found := read_alias(language, name, texts))}


def java_app(root: Path) -> str:
    """The description of the App of a JVM package that only extends the Java class."""
    java = next(language for language in LANGUAGES if language.slug == "java")
    entries = [entry.name for kind in read(root, java)[0] if kind.name == "App" for entry in kind.entries]
    others = [f"`{name}`" for name in entries if name.removeprefix("App.").removesuffix("()") not in VERBS]
    return (
        "`App` is the Java class `dev.spikard.App`, which this package depends on. The "
        f"[Java API reference](api-java.md#app) describes {', '.join(others[:-1])} and {others[-1]}. This package adds "
        "the extension functions below."
    )


def read_python(text: str) -> TypeEntry:
    """Read the Python App with the syntax tree."""
    for node in ast.parse(text).body:
        if isinstance(node, ast.ClassDef) and node.name == "App":
            break
    else:
        raise SurfaceError("no class App")
    offsets = [0]
    for line in text.splitlines(keepends=True):
        offsets.append(offsets[-1] + len(line))
    entry = TypeEntry("App", markdown(ast.get_docstring(node) or "", "python"))
    for function in node.body:
        if not isinstance(function, (ast.FunctionDef, ast.AsyncFunctionDef)):
            continue
        if function.name.startswith("_") and function.name != "__init__":
            continue
        source = signature(text, offsets[function.lineno - 1], ":")
        name = "App()" if function.name == "__init__" else f"App.{function.name}()"
        add(entry.entries, name, Overload(source, markdown(ast.get_docstring(function) or "", "python")))
    return entry


def read_elixir(language: Language, text: str) -> tuple[TypeEntry, dict[str, TypeEntry]]:
    """Read the module of the application: each function with its @doc and @spec, and the documented types."""
    docs = r'(?:  @{tag} (?:"""\n(?P<long>.*?)^  """|"(?P<short>[^\n]*)")\n)?'
    spec = re.compile(
        docs.replace("{tag}", "doc") + r"  (?P<spec>@spec (?P<name>\w+[?!]?)\(.*?)\n  def ", re.DOTALL | re.MULTILINE
    )
    kind = re.compile(
        docs.replace("{tag}", "typedoc") + r"  (?P<spec>@type (?P<name>\w+) ::[^\n]*(?:\n    [^\n]*)*)",
        re.DOTALL | re.MULTILINE,
    )

    def documented(match: re.Match[str]) -> str:
        return markdown(textwrap.dedent(match["long"] or match["short"] or ""), language.fence)

    module = re.search(r'^  @moduledoc """\n(.*?)^  """', text, re.DOTALL | re.MULTILINE)
    if module is None:
        raise SurfaceError("no @moduledoc")
    entry = TypeEntry(language.types[0], markdown(textwrap.dedent(module[1]), language.fence))
    for match in spec.finditer(text):
        source = textwrap.dedent("  " + match["spec"])
        add(entry.entries, f"{entry.name}.{match['name']}()", Overload(source, documented(match)))
    public = set(re.findall(r"^  def (\w+[?!]?)", text, re.MULTILINE))
    if missing := public - {match["name"] for match in spec.finditer(text)}:
        raise SurfaceError(f"no @spec for {', '.join(sorted(missing))}")
    # The type `t` is the application itself. ~keep
    aliases = {
        match["name"]: TypeEntry(match["name"], documented(match), textwrap.dedent("  " + match["spec"]))
        for match in kind.finditer(text)
        if match["name"] != "t"
    }
    return entry, aliases


def read(root: Path, language: Language) -> tuple[list[TypeEntry], list[TypeEntry]]:
    """Read the types and the aliases of a binding, and fail when they do not say how to serve a route."""
    paths = [path for path in sorted(root.glob(language.files)) if not path.name.endswith("_test.go")]
    if not paths:
        raise SurfaceError(f"no file matches {language.files}; run `mise run alef:generate`")
    texts = {path.relative_to(root): path.read_text(encoding="utf-8") for path in paths}
    text = next(iter(texts.values()))
    declared: dict[str, TypeEntry] = {}
    try:
        if language.slug == "python":
            types = [read_python(text)]
        elif language.slug == "elixir":
            entry, declared = read_elixir(language, text)
            types = [entry]
        elif language.slug == "c":
            types = [TypeEntry("App", "", entries=members(language, "App", text, 0, len(text)))]
        else:
            types = read_types(language, texts)
            declared = read_aliases(language, texts)
        required = language.aliases
        if language.slug == "kotlin":
            if declares(language, "App", texts):
                # The aliases belong to the extension functions of the Java class. ~keep
                required = ()
            else:
                types[0].text = java_app(root)
        aliases = follow(language, required, types, declared)
    except SurfaceError as error:
        raise SurfaceError(f"{language.files}: {error}") from error
    check_complete(language, types)
    return types, aliases


def check_complete(language: Language, types: list[TypeEntry]) -> None:
    """Fail when a scan that matched too little would leave the page without a route or a start."""
    names = [re.split(r"[._]", entry.name.removesuffix("()").lower())[-1] for kind in types for entry in kind.entries]
    missing = [verb for verb in VERBS[:5] if verb not in names]
    if missing:
        raise SurfaceError(f"{language.files}: found no function for the methods {', '.join(missing)}")
    if not any(name.startswith(STARTERS) for name in names):
        raise SurfaceError(f"{language.files}: found no function that starts the server")
