#!/usr/bin/env python3
"""Put the application API into the generated API references, and the decision records into the navigation.

Usage:
    python3 scripts/ci/python/docs_reference.py {check,render} [--root PATH]

`alef docs` writes `docs/reference/api-<language>.md` from the Rust API, which has no `App`: each package adds that
class in its own language. alef applies the `[[workspace.sync.text_replacements]]` rules of `alef.toml` to every page
it renders, in `alef docs` and in `alef verify`. `render` writes one rule for each Tier 1 and Tier 2 binding, between two
markers in `alef.toml`. The rule adds an App section, read from the files of the package. `render` also writes the entries
of the decision records in `zensical.toml` from `docs/adr/`.

After a change of the application API, run in this order:

1. `mise run alef:generate`, which writes the packages;
2. `mise run docs:render`, which extracts the complete programs from `examples/`;
3. this script with `render`;
4. `mise run alef:generate` again, which applies the rules to the pages.

Step 4 cannot be `mise run alef:docs`: `alef.toml` is an input of every generated file, and only `alef generate` and
`alef all` record its fingerprint in `.alef-generation.toml`. After step 3 the record is old, so `alef verify` fails.

`check` fails on:
- a public function of the application API without an entry in the page of its language;
- a section or a rule that differs from what the package files give;
- a decision record that the navigation does not list, or lists with another title.

Exit status: 0 when nothing is reported, 1 when something is, 2 when a source cannot be read.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

import app_surface

REPO_ROOT = Path(__file__).resolve().parents[3]
ALEF = "alef.toml"
NAVIGATION = "zensical.toml"
RECORDS = "docs/adr"
BEGIN = "# ~keep docs_reference.py render writes the rules between this line and the end marker."
END = "# ~keep End of the rules of docs_reference.py."
SECTION = "### App\n"
EXIT_UNREADABLE = 2
REFRESH = "run docs_reference.py render, then `mise run alef:generate`"
# The title of the page, an App section from an earlier run, and the first heading after it. ~keep
SEARCH = r'(?s)(<span class="version-badge">[^\n]*</span>\n\n)(?:### App\n.*?\n)?(### (?:Functions|Types)\n)'
RECORDS_RE = re.compile(
    r'(?P<head>\{ "Architecture Decisions" = \[\n(?:    \{ "ADR Overview"[^\n]*\n)?)(?P<entries>.*?)(?=  \] \},\n)',
    re.DOTALL,
)


class SourceError(Exception):
    """A source file does not have the form this script needs."""


def page_of(language: app_surface.Language) -> str:
    """The API reference of a language."""
    return f"docs/reference/api-{language.slug}.md"


def example(root: Path, language: app_surface.Language) -> list[str]:
    """The complete first program of a language, which docs_build.py extracts from examples/."""
    if not language.example:
        return []
    name = f"docs/snippets/{language.slug}/hello-world/app.md"
    path = root / name
    if not path.is_file():
        raise SourceError(f"{name} does not exist; run `mise run docs:render`")
    return ["A complete program:", path.read_text(encoding="utf-8").strip("\n")]


def section(root: Path, language: app_surface.Language) -> str:
    """The App section of the page of a language."""
    types, aliases = app_surface.read(root, language)
    blocks = [
        SECTION.rstrip("\n"),
        (
            f"Every {language.title} program starts here: create the application, register a handler for each route, "
            "and start the server."
        ),
        types[0].text,
        *example(root, language),
    ]
    if language.handler:
        blocks += ["#### Handlers", language.handler]
    for alias in aliases:
        blocks += [f"#### {alias.name}", alias.text, fenced(language, alias.signature)]
    for kind in types:
        if kind is not types[0]:
            blocks += [f"#### {kind.name}", kind.text]
        for entry in kind.entries:
            blocks.append(heading(entry))
            for overload in entry.overloads:
                blocks += [overload.text, fenced(language, overload.signature)]
    text = "\n\n".join(block for block in blocks if block) + "\n"
    for reserved in ("\n### ", "'''", "{version}", "{python_version}", "{ruby_version}", "{r_version}"):
        if reserved in text[len(SECTION) :]:
            raise SourceError(f"{language.files}: a rule of {ALEF} cannot hold {reserved.strip()!r}")
    return text


def heading(entry: app_surface.Entry) -> str:
    """The line that marks the entry of a function in a page."""
    return f"#### {entry.name}"


def fenced(language: app_surface.Language, code: str) -> str:
    """Render a declaration."""
    return f"```{language.fence}\n{code}\n```" if code else ""


def rules(sections: dict[str, str]) -> str:
    """The rules of every page, in the replacement syntax of the regex crate."""
    return "\n".join(
        f"[[workspace.sync.text_replacements]]\npath = \"{page}\"\nsearch = '{SEARCH}'\n"
        f"replace = '''\n${{1}}{text.replace('$', '$$')}\n${{2}}'''\n"
        for page, text in sections.items()
    )


def between_markers(text: str) -> tuple[int, int]:
    """The offsets of the rules in alef.toml."""
    if text.count(BEGIN) != 1 or text.count(END) != 1 or text.index(BEGIN) > text.index(END):
        raise SourceError(f"{ALEF}: needs the line {BEGIN!r} and, below it, the line {END!r}, once each")
    return text.index(BEGIN) + len(BEGIN) + 1, text.index(END)


def record_entries(root: Path) -> str:
    """The navigation entries of the decision records."""
    lines = []
    for path in sorted((root / RECORDS).glob("[0-9]*.md")):
        title = re.search(r"^# (.+)$", path.read_text(encoding="utf-8"), re.MULTILINE)
        if title is None:
            raise SourceError(f"{RECORDS}/{path.name}: has no title")
        label = json.dumps(f"ADR {path.name[:4]} - {title[1].strip()}", ensure_ascii=False)
        lines.append(f'    {{ {label} = "adr/{path.name}" }},\n')
    if not lines:
        raise SourceError(f"{RECORDS}: holds no decision record")
    return "".join(lines)


def navigation(root: Path) -> tuple[str, re.Match[str]]:
    """The site configuration and the part of it that lists the decision records."""
    text = (root / NAVIGATION).read_text(encoding="utf-8")
    if match := RECORDS_RE.search(text):
        return text, match
    raise SourceError(f'{NAVIGATION}: has no group "Architecture Decisions"')


def page_section(text: str) -> str:
    """The App section that a page holds, or nothing."""
    found = re.search(r"^### App\n.*?(?=\n### |\Z)", text, re.DOTALL | re.MULTILINE)
    return found[0] if found else ""


def collapsed(text: str) -> str:
    """The text as alef writes it into a page, with one blank line for each run of them."""
    return re.sub(r"\n{3,}", "\n\n", text)


def check(root: Path) -> int:
    """Compare every page, the rules and the navigation with their sources."""
    problems: list[str] = []
    sections: dict[str, str] = {}
    functions = 0
    unread = 0
    for language in app_surface.LANGUAGES:
        page = page_of(language)
        path = root / page
        held = page_section(path.read_text(encoding="utf-8")) if path.is_file() else ""
        try:
            entries = [entry for kind in app_surface.read(root, language)[0] for entry in kind.entries]
            functions += len(entries)
            missing = [entry.name for entry in entries if heading(entry) not in held.splitlines()]
            problems += [f"{page}: no entry for {name}" for name in missing]
            sections[page] = section(root, language)
        except (SourceError, app_surface.SurfaceError) as error:
            unread += 1
            problems.append(f"{page}: {error}")
            continue
        if not missing and collapsed(held) != collapsed(sections[page]):
            problems.append(f"{page}: the App section is out of date; {REFRESH}")
    text = (root / ALEF).read_text(encoding="utf-8")
    start, stop = between_markers(text)
    if not unread and text[start:stop] != rules(sections):
        problems.append(f"{ALEF}: the App sections are out of date; {REFRESH}")
    _, records = navigation(root)
    expected = record_entries(root).splitlines()
    listed = records["entries"].splitlines()
    problems += [f"{NAVIGATION}: does not list {line.strip()}" for line in expected if line not in listed]
    problems += [
        f"{NAVIGATION}: lists no decision record with {line.strip()}" for line in listed if line not in expected
    ]
    print(f"{len(sections)} pages, {functions} functions and {len(expected)} decision records compared")
    for problem in problems:
        print(problem)
    print(f"{len(problems)} problems")
    if unread:
        return EXIT_UNREADABLE
    return 1 if problems else 0


def render(root: Path) -> int:
    """Write the rules and the navigation entries."""
    sections = {page_of(language): section(root, language) for language in app_surface.LANGUAGES}
    text = (root / ALEF).read_text(encoding="utf-8")
    start, stop = between_markers(text)
    configuration, records = navigation(root)
    outputs = {
        ALEF: (text, text[:start] + rules(sections) + text[stop:]),
        NAVIGATION: (
            configuration,
            configuration[: records.start("entries")] + record_entries(root) + configuration[records.end("entries") :],
        ),
    }
    for name, (before, after) in outputs.items():
        if before != after:
            (root / name).write_text(after, encoding="utf-8")
            print(f"wrote {name}")
    print(f"rendered {len(sections)} App sections")
    return 0


def main() -> int:
    """Run one command and return the process exit status."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("command", choices=("check", "render"))
    parser.add_argument("--root", type=Path, default=REPO_ROOT, help="repository tree to use")
    arguments = parser.parse_args()
    try:
        return {"check": check, "render": render}[arguments.command](arguments.root.resolve())
    except (SourceError, app_surface.SurfaceError, OSError) as error:
        print(f"error: {error}", file=sys.stderr)
        return EXIT_UNREADABLE


if __name__ == "__main__":
    sys.exit(main())
