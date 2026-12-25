"""Write llms.txt and llms-full.txt from the navigation, the pages and the examples.

llms.txt has one line for each page of the navigation in zensical.toml: the title there, the address on the site, and
the first paragraph of the page. llms-full.txt has the text of the pages under FULL_SECTIONS, then one complete program
for each Tier 1 language, which is the region docs_regions.QUICKSTART of examples/<language>/.

The full text keeps a code block only when it comes from an example, or is shell, configuration or output. Any other
block was written by hand and no test runs it, so a note takes its place.

docs_build.py puts both files into the site. alef can render an llms.txt from a template, but it does not read the
navigation or the pages.
"""

from __future__ import annotations

import posixpath
import re
import tomllib
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any

import docs_facts
import docs_regions

if TYPE_CHECKING:
    from collections.abc import Callable
    from pathlib import Path

CONFIG = "zensical.toml"
INDEX = "llms.txt"
FULL = "llms-full.txt"
# Pages at the top level of the navigation have no section of their own. ~keep
TOP_SECTION = "Overview"
FULL_SECTIONS = ("Getting Started", "Guides")
MATURITY = "Experimental and pre-1.0: APIs change between releases."
OMITTED = "[Code omitted: no tested example backs it yet.]"
DESCRIPTION_LIMIT = 300
MAX_INCLUDE_DEPTH = 5
# Stands for the workspace version in the text that `docs_build.py check` searches for a typed version. ~keep
PLACEHOLDER = {"version": "VERSION", "version_minor": "VERSION"}

FRONT_MATTER_RE = re.compile(r"\A---\n(.*?)^---\n", re.DOTALL | re.MULTILINE)
FRONT_STATUS_RE = re.compile(r"^status:\s*(\w+)", re.MULTILINE)
FRONT_TITLE_RE = re.compile(r"""^title:\s*["']?(.+?)["']?\s*$""", re.MULTILINE)
INCLUDE_RE = re.compile(r'^(?P<indent>[ \t]*)--8<--[ \t]+"(?P<name>[^"]+)"[ \t]*$', re.MULTILINE)
HTML_COMMENT_RE = re.compile(r"^[ \t]*<!--.*?-->[ \t]*\n?", re.DOTALL | re.MULTILINE)
HEADING_RE = re.compile(r"^(#{1,6})\s")
# Blocks that are not prose: lists, tables, HTML, admonitions, tabs, images, rules, includes and indented content. ~keep
NOT_PROSE_RE = re.compile(r"[ \t]|[-*+][ \t]|\d+[.)][ \t]|[|<>]|!!!|\?\?\?|===|!\[|---|\*\*\*|--8<--|\{[%#]")
LINK_RE = re.compile(r"!?\[([^\]]*)\]\([^)]*\)")
RELATIVE_LINK_RE = re.compile(r"\]\((?![a-z][a-z0-9+.-]*:|/)(?P<path>[^)#\s]*)(?P<anchor>#[^)\s]*)?")
SENTENCE_RE = re.compile(r"(?<=[.!?])\s+(?=[A-Z`\[])")


@dataclass(frozen=True)
class Page:
    """One page of the navigation."""

    section: str
    title: str
    path: str


def navigation(root: Path) -> list[Page]:
    """Every page of the navigation, in its order."""

    def walk(entries: list[Any], section: str) -> list[Page]:
        pages = []
        for entry in entries:
            if not isinstance(entry, dict) or len(entry) != 1:
                raise docs_facts.FactError(f"{CONFIG}: a navigation entry needs one title: {entry!r}")
            ((title, target),) = entry.items()
            if isinstance(target, list):
                pages += walk(target, f"{section}: {title}" if section else title)
            else:
                pages.append(Page(section or TOP_SECTION, title, target))
        return pages

    return walk(project(root).get("nav", []), "")


def project(root: Path) -> dict[str, Any]:
    """The site settings."""
    return tomllib.loads(docs_facts.read(root, CONFIG))["project"]


def address(site_url: str, path: str) -> str:
    """The address of a file under docs/: a page has a directory of its own, and another file keeps its name."""
    if path.endswith(".md"):
        path = re.sub(r"(?:(?<=/)|^)index$", "", path.removesuffix(".md"))
        path = f"{path.rstrip('/')}/" if path else ""
    return f"{site_url.rstrip('/')}/{path}"


def built_file(path: str) -> str:
    """Where the site has a page."""
    return address("", path).lstrip("/") + "index.html"


def outside_code(text: str, change: Callable[[str], str]) -> str:
    """Change the text between the fenced blocks."""
    lines = text.splitlines(keepends=True)
    parts, position = [], 0
    for block in docs_regions.code_blocks(text):
        parts += [change("".join(lines[position : block.line - 1])), *lines[block.line - 1 : block.end]]
        position = block.end
    return "".join([*parts, change("".join(lines[position:]))])


def describe(text: str) -> str:
    """The first paragraph of a page without its markup, up to the sentence that passes the limit.

    Generated reference pages have none: their text starts below a heading of level 3. They give their title. A decision
    record gives its status, because it starts with the problem it solved, which can be long gone, or with a plan.
    """
    front = FRONT_MATTER_RE.match(text)
    if front and (status := FRONT_STATUS_RE.search(front[1])):
        return f"Decision record, {status[1]}."
    title = FRONT_TITLE_RE.search(front[1]) if front else None
    body = text[front.end() :] if front else text
    for block in docs_regions.code_blocks(body)[::-1]:
        lines = body.splitlines(keepends=True)
        body = "".join([*lines[: block.line - 1], "\n", *lines[block.end :]])
    for paragraph in re.split(r"\n[ \t]*\n", HTML_COMMENT_RE.sub("", body)):
        block = paragraph.strip("\n")
        heading = HEADING_RE.match(block)
        if heading and len(heading[1]) > 2:  # noqa: PLR2004
            break
        if not block or heading or NOT_PROSE_RE.match(block):
            continue
        sentences = SENTENCE_RE.split(" ".join(LINK_RE.sub(r"\1", block).split()))
        description = sentences[0]
        for sentence in sentences[1:]:
            if len(description) + len(sentence) >= DESCRIPTION_LIMIT:
                break
            description += f" {sentence}"
        return description
    return f"{title[1]}." if title else ""


def expand(root: Path, text: str, facts: dict[str, str], verbatim: frozenset[str], depth: int = 0) -> str:
    """Replace the variables of a page, and each include with the file it names, at its indentation.

    `verbatim` names the snippets that come from a region. Braces in them are code, not a variable.
    """

    def content(match: re.Match[str]) -> str:
        # The base paths of the site configuration, in its order. ~keep
        for base in (docs_regions.SNIPPETS, "docs", "."):
            path = root / base / match["name"]
            if path.is_file() and depth < MAX_INCLUDE_DEPTH:
                included = path.read_text(encoding="utf-8").rstrip("\n")
                if path.relative_to(root).as_posix() not in verbatim:
                    included = expand(root, included, facts, verbatim, depth + 1)
                return "\n".join(f"{match['indent']}{line}".rstrip() for line in included.split("\n"))
        raise docs_facts.FactError(f"{FULL}: cannot include {match['name']}")

    return INCLUDE_RE.sub(content, docs_facts.render(text, facts)[0])


def omit_untested_code(text: str, regions: list[docs_regions.Region], allowed: Callable[..., bool]) -> str:
    """Put a note in the place of each block that no example and no allowed language covers."""
    tested = {(region.fence, region.code) for region in regions}
    lines = text.splitlines(keepends=True)
    for block in reversed(docs_regions.code_blocks(text)):
        if (block.language, block.code) not in tested and not allowed(block):
            fence = lines[block.line - 1]
            indent = fence[: len(fence) - len(fence.lstrip(" \t>"))]
            lines[block.line - 1 : block.end] = [f"{indent}{OMITTED}\n"]
    return "".join(lines)


def full_page(
    root: Path,
    page: Page,
    facts: dict[str, str],
    regions: list[docs_regions.Region],
    allowed: Callable[..., bool],
) -> str:
    """The text of one page: includes resolved, variables replaced, untested code left out, links absolute."""
    site_url = project(root)["site_url"]

    def link(match: re.Match[str]) -> str:
        target = page.path
        if match["path"]:
            target = posixpath.normpath(posixpath.join(posixpath.dirname(page.path), match["path"]))
        return f"]({address(site_url, target)}{match['anchor'] or ''}"

    text = FRONT_MATTER_RE.sub("", docs_facts.read(root, f"docs/{page.path}"))
    verbatim = frozenset(region.snippet for region in regions)
    text = omit_untested_code(expand(root, text, facts, verbatim), regions, allowed)
    text = outside_code(text, lambda part: RELATIVE_LINK_RE.sub(link, HTML_COMMENT_RE.sub("", part)))
    return f"Source: {address(site_url, page.path)}\n\n{text.strip()}\n"


def generate(
    root: Path, facts: dict[str, str], regions: list[docs_regions.Region], allowed: Callable[..., bool]
) -> tuple[dict[str, str], list[str]]:
    """Write both files. Returns their text by name, and the problems that leave something out of them."""
    site = project(root)
    pages = navigation(root)
    problems = [] if pages else [f"{CONFIG}: the navigation has no page"]
    intro = f"# {site['site_name']}\n\n> {site['site_description'].rstrip('.')}. {MATURITY}\n"

    index: dict[str, list[str]] = {}
    present = []
    for page in pages:
        path = root / "docs" / page.path
        if not page.path.endswith(".md") or not path.is_file():
            problems.append(f"{CONFIG}: the navigation names docs/{page.path}, which does not exist")
            continue
        present.append(page)
        description = describe(docs_facts.render(path.read_text(encoding="utf-8"), facts)[0])
        if not description:
            problems.append(f"docs/{page.path}: has no first paragraph to describe it in {INDEX}")
        line = f"- [{page.title}]({address(site['site_url'], page.path)})"
        index.setdefault(page.section, []).append(f"{line}: {description}" if description else line)
    sections = [f"## {section}\n\n" + "\n".join(lines) + "\n" for section, lines in index.items()]
    pointer = (
        f"The guides in one file, with a complete program per Tier 1 language: {address(site['site_url'], FULL)}\n"
    )

    chosen = [page for page in present if page.section in FULL_SECTIONS]
    problems += [
        f"{CONFIG}: section {section} has no page for {FULL}"
        for section in FULL_SECTIONS
        if section not in {page.section for page in chosen}
    ]
    parts = [intro, f"Every page of the documentation: {address(site['site_url'], INDEX)}\n"]
    parts += [full_page(root, page, facts, regions, allowed) for page in chosen]
    parts.append("# Complete examples\n\nThe tests of the repository start each program and check its responses.\n")
    found = {region.snippet: region for region in regions}
    for language in (name for name, tier in docs_facts.language_tiers(root).items() if tier == 1):
        region = found.get(f"{docs_regions.SNIPPETS}/{language}/{docs_regions.QUICKSTART}")
        if region is None:
            problems.append(f"{FULL}: Tier 1 language {language} has no example region for {docs_regions.QUICKSTART}")
        else:
            parts.append(f"## {docs_facts.LABELS[language]}\n\n`{region.source}`:\n\n{region.markdown}")
    return {INDEX: "\n".join([intro, pointer, *sections]), FULL: "\n".join(parts)}, problems
