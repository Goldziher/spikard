#!/usr/bin/env python3
"""Check the sources of the documentation, render what is generated from them, and build the site.

Usage:
    python3 scripts/ci/python/docs_build.py {check,render,build,serve} [--root PATH] [--strict]

`check` fails on:
- a fenced code block that is not a region of a program in examples/, unless its language is shell, configuration or
  output (ALLOWED), its title names a manifest of its language (MANIFESTS), or docs_unsourced_blocks.txt
  lists it;
- an entry of docs_unsourced_blocks.txt whose block is gone, and more entries than UNSOURCED_LIMIT. The list holds the
  blocks written by hand before the examples existed. The limit only goes down;
- a region that no page or README includes, an include that no snippet resolves, and a snippet that differs from its
  region;
- a version of Spikard typed into a page or a README template, and a variable that docs_facts.py does not define;
- a value that two files state differently, and a README.md or facts partial that is out of date;
- a table row typed into the support matrix page, whose tables docs_support_matrix.py generates;
- a page of the navigation that llms.txt cannot describe, a Tier 1 language without a complete program for
  llms-full.txt, a typed version in the navigation, and a hand-written copy of either file;
- a language whose complete program is not the quickstart of its package README;
- a program of the public agent skill that is not a region (docs_skill.py).

`render` writes the snippets, the programs of the skill, the facts partial and README.md, and removes finished entries
from the list. `build` runs the check, then builds the site into site/ from a copy of docs/ in which every variable has
its value, and adds the llms.txt and llms-full.txt that docs_llms.py writes. It fails when the site has no page at the
address of a problem type URI that the Rust crates contain. `serve` does the same and rebuilds the copy on each change.

Exit status: 0 when nothing is reported, 1 when something is, 2 when there was no region, page or block to check.
"""

from __future__ import annotations

import argparse
import re
import shutil
import subprocess
import sys
import time
import tomllib
from collections import Counter
from pathlib import Path

import docs_facts
import docs_llms
import docs_regions
import docs_skill
import docs_support_matrix
from docs_snippet_check import check_includes

REPO_ROOT = Path(__file__).resolve().parents[3]
UNSOURCED = "scripts/ci/python/docs_unsourced_blocks.txt"
# Lower this number when the list gets shorter; `render` says to which one. Never raise it. ~keep
UNSOURCED_LIMIT = 95
STAGE = "target/docs-site"
SITE = "site"
CONFIG = docs_llms.CONFIG
CHANGELOG = "CHANGELOG.md"
SUPPORT_PAGE = "docs/reference/support-matrix.md"
# The registry of problem codes, and every crate source that can write a type URI itself. ~keep
PROBLEM_CODES = "crates/spikard-core/src/problem_code.rs"
RUST_SOURCES = "crates/*/src/**/*.rs"
POLL_SECONDS = 1.0
EXIT_NOTHING_CHECKED = 2
# Pages that moved, from the old address to the new one. ~keep
REDIRECTS = {"reference/feature-parity": "reference/support-matrix"}

# Decision records quote other designs, and alef generates these reference pages from the Rust API. ~keep
GENERATED = (
    "docs/adr/",
    "docs/reference/api-",
    "docs/reference/configuration.md",
    "docs/reference/errors.md",
    "docs/reference/types.md",
)
# Migration guides show code of older releases on purpose. ~keep
OLD_CODE = ("docs/migration/",)
# These pages are about releases, so they name them. ~keep
RELEASE_PAGES = ("docs/migration/", "docs/roadmap.md")

# The file name of a migration guide holds the versions it is about, so a link to one types no version. ~keep
MIGRATION_PAGE_RE = re.compile(r"(?<![\w.])v\d+\.\d+-to-v\d+\.\d+\.md")

ALLOWED = frozenset(
    {"bash", "caddyfile", "console", "diff", "dockerfile", "gradle", "http", "ini", "json", "mermaid", "nginx"}
    | {"powershell", "sh", "shell", "text", "toml", "xml", "yaml"}
)
# The fence language of each manifest that a dependency line can name in its title. ~keep
MANIFESTS = {
    "Gemfile": "ruby",
    "Package.swift": "swift",
    "build.gradle.kts": "kotlin",
    "build.zig.zon": "zig",
    "mix.exs": "elixir",
}

# Pages promise what starts at this release, so only a version constraint on it counts as typed. ~keep
MILESTONE = "1.0.0"
# What makes the first two numbers of a version a version of Spikard: `Zig 0.18` has none of these before it. ~keep
CONSTRAINT = (
    r"(?:~>\s*|[\^@:~]|[=~<>]=\s*|(?<!\w)v|<version>|from: \"|(?<![\w-])version\s*[:=]\s*[\"']|--version[ =]"
    r"|spikard[\w/-]*[\"']?\s*[:=]\s*[\"']|spikard[\w/-]*-)"
)
PRERELEASE = r"(?:-(?:alpha|beta|rc)(?:\.?\d+)*)?"
# A longer number is another version: 0.18.01 and 0.18.0.1 are not 0.18.0. ~keep
VERSION_END = r"(?!\d|\.\d)"

INCLUDE_RE = re.compile(r'^[ \t]*--8<--[ \t]+"([^"]+)"', re.MULTILINE)
PROBLEM_BASE_RE = re.compile(r'PROBLEM_BASE_URI: &str = "([^"]+)"')
PROBLEM_SLUG_RE = re.compile(r'^\s*slug: "([^"]+)"', re.MULTILINE)
RELEASED_RE = re.compile(r"^## \[(\d[^\]]*)\]", re.MULTILINE)


def load_facts(root: Path) -> dict[str, str]:
    """The value of every variable a page can name."""
    return docs_facts.load(root) | docs_support_matrix.variables(root)


def sources(root: Path) -> list[Path]:
    """The hand-written pages, the snippets and the README templates."""
    pages = [*sorted((root / "docs").rglob("*.md")), *sorted((root / docs_facts.TEMPLATES).rglob("*"))]
    pages = [page for page in pages if page.is_file() and page != root / docs_facts.FACTS_PARTIAL]
    return [page for page in pages if not page.relative_to(root).as_posix().startswith(GENERATED)]


def read_unsourced(root: Path) -> dict[str, list[str]]:
    """Read the digests of the blocks written by hand before the examples existed, by page."""
    path = root / UNSOURCED
    listed: dict[str, list[str]] = {}
    for line in path.read_text(encoding="utf-8").splitlines() if path.is_file() else []:
        name, digest = line.split()
        listed.setdefault(name, []).append(digest)
    return listed


def unsourced_blocks(
    root: Path, regions: list[docs_regions.Region]
) -> tuple[Counter[str], dict[str, list[docs_regions.CodeBlock]]]:
    """Sort every block. Returns the number of each kind, and the blocks that need a region, by page."""
    kinds: Counter[str] = Counter()
    unsourced: dict[str, list[docs_regions.CodeBlock]] = {}
    snippets = {region.snippet for region in regions}
    for page in sources(root):
        name = page.relative_to(root).as_posix()
        if name.startswith(OLD_CODE):
            continue
        for block in docs_regions.code_blocks(page.read_text(encoding="utf-8")):
            if name in snippets:
                # `check_regions` compares the whole file with its region. ~keep
                kinds["from a region"] += 1
            elif needs_no_region(block):
                kinds["shell, configuration or output"] += 1
            else:
                kinds["written by hand"] += 1
                unsourced.setdefault(name, []).append(block)
    return kinds, unsourced


def needs_no_region(block: docs_regions.CodeBlock) -> bool:
    """Whether a page may hold the block without an example: shell, configuration, output or a manifest line."""
    return block.language in ALLOWED or MANIFESTS.get(block.title) == block.language


def check_blocks(root: Path, regions: list[docs_regions.Region]) -> tuple[int, list[str]]:
    """Report each block that needs a region and is not on the list, and each entry that is finished."""
    kinds, unsourced = unsourced_blocks(root, regions)
    listed = read_unsourced(root)
    problems = []
    if (total := sum(map(len, listed.values()))) > UNSOURCED_LIMIT:
        problems.append(
            f"{UNSOURCED}: holds {total} entries, more than the {UNSOURCED_LIMIT} that UNSOURCED_LIMIT allows; "
            "take the new block from an example"
        )
    for name in sorted(unsourced.keys() | listed.keys()):
        entries = Counter(listed.get(name, []))
        for block in unsourced.get(name, []):
            if entries[block.digest]:
                entries[block.digest] -= 1
            else:
                kind = f"{block.language} block" if block.language else "block without a language"
                problems.append(f"{name}:{block.line}: {kind} is not a region of a program in examples/")
        if left := sum(entries.values()):
            problems.append(f"{UNSOURCED}: {left} finished entries for {name}; run `mise run docs:render`")
    print(f"blocks   {sum(kinds.values())}: " + ", ".join(f"{count} {kind}" for kind, count in sorted(kinds.items())))
    return sum(kinds.values()), problems


def check_regions(root: Path, regions: list[docs_regions.Region]) -> list[str]:
    """Report each region whose snippet is missing or different."""
    problems = []
    for region in regions:
        path = root / region.snippet
        if not path.is_file():
            problems.append(
                f"{region.source}: region {region.name} has no {region.snippet}; run `mise run docs:render`"
            )
        elif path.read_text(encoding="utf-8") != region.markdown:
            problems.append(f"{region.snippet}: differs from {region.source}; run `mise run docs:render`")
    return problems


def version_pattern(root: Path, facts: dict[str, str]) -> re.Pattern[str]:
    """Match the workspace version, every released version, and a constraint on one or on its first two numbers."""
    released = RELEASED_RE.findall((root / CHANGELOG).read_text(encoding="utf-8"))
    versions = sorted({facts["version"], *released}, key=len, reverse=True)
    bare = "|".join(re.escape(version) for version in versions if version != MILESTONE)
    pinned = "|".join(re.escape(version) for version in (*versions, facts["version_minor"]))
    end = PRERELEASE + VERSION_END
    return re.compile(rf"{CONSTRAINT}(?:{pinned}){end}|(?<![\d.])(?:{bare or '(?!)'}){end}")


def verbatim_snippets(regions: list[docs_regions.Region]) -> frozenset[str]:
    """The snippets that hold the code of a region. Braces in them are code, so no variable is replaced there."""
    return frozenset(region.snippet for region in regions)


def check_facts(root: Path, facts: dict[str, str], regions: list[docs_regions.Region]) -> tuple[int, list[str]]:
    """Report typed versions, unknown variables, and values that two files state differently."""
    verbatim = verbatim_snippets(regions)
    compared, problems = docs_facts.problems(root, facts)
    typed = version_pattern(root, facts)
    used: Counter[str] = Counter()
    for page in sources(root):
        name = page.relative_to(root).as_posix()
        text = page.read_text(encoding="utf-8")
        if not name.startswith(RELEASE_PAGES):
            searched = MIGRATION_PAGE_RE.sub("", text)
            for match in typed.finditer(searched):
                line = searched.count("\n", 0, match.start()) + 1
                problems.append(f"{name}:{line}: typed version {match[0].strip()}; use {{{{ version }}}}")
        if name.startswith("docs/") and name not in verbatim:
            used.update(docs_facts.VARIABLE_RE.findall(text))
            problems += [f"{name}: unknown variable {left}" for left in docs_facts.render(text, facts)[1]]
    support = (root / SUPPORT_PAGE).read_text(encoding="utf-8") if (root / SUPPORT_PAGE).is_file() else ""
    if re.search(r"^\s*\|", support, re.MULTILINE):
        problems.append(f"{SUPPORT_PAGE}: holds a typed table row; docs_support_matrix.py generates the tables")
    problems += [
        f"{SUPPORT_PAGE}: does not show {name}"
        for name in facts
        if name.startswith("support.") and name not in docs_facts.VARIABLE_RE.findall(support)
    ]
    readme, left = docs_facts.render_readme(root, facts, verbatim)
    problems += [f"{docs_facts.README_TEMPLATE}: unknown variable {expression}" for expression in left]
    for name, expected in ((docs_facts.README, readme), (docs_facts.FACTS_PARTIAL, docs_facts.facts_partial(facts))):
        path = root / name
        if not path.is_file() or path.read_text(encoding="utf-8") != expected:
            problems.append(f"{name}: out of date; run `mise run docs:render`")
    print(f"facts    {len(facts)} defined, {compared} compared with a second file, {used.total()} uses in docs/")
    return used.total(), problems


def names_release_page(line: str) -> bool:
    """Whether a line of llms.txt is the entry of a page that is about releases, and can name them."""
    link = re.search(r"\]\(https?://[^)\s]+\)", line)
    pages = [page.removeprefix("docs/").removesuffix(".md") for page in RELEASE_PAGES]
    return link is not None and any(f"/{page.rstrip('/')}/" in link[0] for page in pages)


def check_llms(root: Path, facts: dict[str, str], regions: list[docs_regions.Region]) -> list[str]:
    """Report what llms.txt and llms-full.txt would leave out, and a version in them that no variable gave."""
    texts, problems = docs_llms.generate(root, facts | docs_llms.PLACEHOLDER, regions, needs_no_region)
    problems += [
        f"docs/{name}: is written by the build; delete this file" for name in texts if (root / "docs" / name).exists()
    ]
    # `check_facts` reads the pages. The titles and the site description come from the configuration. ~keep
    typed = version_pattern(root, facts)
    problems += [
        f"{docs_llms.INDEX}: typed version in the line {line!r}"
        for line in texts[docs_llms.INDEX].splitlines()
        if typed.search(line) and not names_release_page(line)
    ]
    pages = len(docs_llms.navigation(root))
    print(f"llms     {pages} pages in the navigation, {len(texts[docs_llms.FULL])} characters of full text")
    return problems


def as_alef_writes(markdown: str) -> str:
    """The text as `alef readme` writes it: alef keeps one blank line of a run, also in a code block."""
    return re.sub(r"\n{3,}", "\n\n", markdown).rstrip("\n")


def check_quickstarts(root: Path, regions: list[docs_regions.Region]) -> list[str]:
    """Report each package README that does not show the complete program of its language."""
    programs = {region.snippet: region for region in regions}
    compared, problems = 0, []
    for crate in tomllib.loads(docs_facts.read(root, docs_facts.ALEF)).get("crates", []):
        for language, entry in crate.get("readme", {}).get("languages", {}).items():
            region = programs.get(f"{docs_regions.SNIPPETS}/{language}/{docs_regions.QUICKSTART}")
            if region is None:
                continue
            compared += 1
            readme = root / entry.get("output_path", f"packages/{language}/README.md")
            if entry.get("snippets", {}).get("quickstart") != docs_regions.QUICKSTART:
                problems.append(
                    f'{docs_facts.ALEF}: the {language} README needs snippets.quickstart = "{docs_regions.QUICKSTART}"'
                )
            elif not readme.is_file() or as_alef_writes(region.markdown) not in readme.read_text(encoding="utf-8"):
                name = readme.relative_to(root).as_posix()
                problems.append(f"{name}: does not contain {region.snippet}; run `mise run readme:generate`")
    print(f"readmes  {compared} compared with the complete program of their language")
    return problems


def check(root: Path) -> int:
    """Run every check and return the exit status."""
    regions, files, problems = docs_regions.read_regions(root)
    print(f"regions  {len(regions)} extracted from {files} example files")
    pages = sources(root)
    print(f"pages    {len(pages)} checked")
    problems += check_regions(root, regions)
    problems += check_includes(root, [page for page in pages if page.is_relative_to(root / "docs")])
    blocks, found = check_blocks(root, regions)
    problems += found
    facts = load_facts(root)
    uses, found = check_facts(root, facts, regions)
    problems += found
    problems += check_llms(root, facts, regions)
    problems += check_quickstarts(root, regions)
    problems += docs_skill.check(root, regions)
    for problem in dict.fromkeys(problems):
        print(problem)
    print(f"{len(dict.fromkeys(problems))} problems")
    empty = [
        noun
        for noun, count in (("region", len(regions)), ("page", len(pages)), ("block", blocks), ("variable", uses))
        if not count
    ]
    if empty:
        print(f"error: found no {' and no '.join(empty)} to check", file=sys.stderr)
        return EXIT_NOTHING_CHECKED
    return 1 if problems else 0


def write(path: Path, content: bytes) -> bool:
    """Write a file only when its content changes, so a watcher sees only real changes."""
    if path.is_file() and path.read_bytes() == content:
        return False
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(content)
    return True


def render(root: Path) -> int:
    """Write everything that is generated from the examples and the facts."""
    regions, _, problems = docs_regions.read_regions(root)
    skill = docs_skill.fill(root, regions)
    problems += skill.problems
    if problems:
        print("\n".join(problems), file=sys.stderr)
        return 1
    facts = docs_facts.load(root)
    outputs = {region.snippet: region.markdown for region in regions} | skill.pages
    outputs[docs_facts.FACTS_PARTIAL] = docs_facts.facts_partial(facts)
    changed = [name for name, text in outputs.items() if write(root / name, text.encode())]
    # The README contains snippets, so it comes after them. ~keep
    if write(root / docs_facts.README, docs_facts.render_readme(root, facts, verbatim_snippets(regions))[0].encode()):
        changed.append(docs_facts.README)
    _, unsourced = unsourced_blocks(root, regions)
    kept = []
    for name, entries in read_unsourced(root).items():
        present = Counter(entries) & Counter(block.digest for block in unsourced.get(name, []))
        kept += [f"{name} {digest}\n" for digest in present.elements()]
    if write(root / UNSOURCED, "".join(sorted(kept)).encode()):
        changed.append(UNSOURCED)
    for name in changed:
        print(f"wrote {name}")
    print(f"rendered {len(regions)} regions, changed {len(changed)} files")
    if len(kept) < UNSOURCED_LIMIT:
        print(f"{UNSOURCED} has {len(kept)} entries: lower UNSOURCED_LIMIT in docs_build.py from {UNSOURCED_LIMIT}")
    return 0


def stage(root: Path) -> Path:
    """Copy the site sources, with every variable replaced, and return the directory of the copy."""
    facts = load_facts(root)
    target = root / STAGE
    regions = docs_regions.read_regions(root)[0]
    verbatim = {root / name for name in verbatim_snippets(regions)}
    rendered = {page for page in sources(root) if page.is_relative_to(root / "docs")} - verbatim
    files = [root / CONFIG, *(path for path in (root / "docs").rglob("*") if path.is_file())]
    for page in rendered:
        # Snippet includes resolve against the repository root too, for example the changelog. ~keep
        files += [
            root / name
            for name in INCLUDE_RE.findall(page.read_text(encoding="utf-8"))
            if (root / name).is_file() and not (root / "docs" / name).is_file()
        ]
    for path in files:
        content = path.read_bytes()
        if path in rendered:
            content = docs_facts.render(content.decode("utf-8"), facts)[0].encode()
        write(target / path.relative_to(root), content)
    expected = {target / path.relative_to(root) for path in files}
    # `check` reports the problems of these files. A preview shows what there is. ~keep
    texts, _ = docs_llms.generate(root, facts, regions, needs_no_region)
    for name, text in texts.items():
        write(target / "docs" / name, text.encode())
        expected.add(target / "docs" / name)
    for path in (target / "docs").rglob("*"):
        if path.is_file() and path not in expected:
            path.unlink()
    return target


def write_redirects(site: Path) -> None:
    """Send the readers of a page that moved to its new address."""
    for old, new in REDIRECTS.items():
        if not (site / new / "index.html").is_file():
            raise docs_facts.FactError(f"the redirect from {old} leads to {new}, which the site does not have")
        target = f"{'../' * (old.count('/') + 1)}{new}/"
        page = (
            '<!doctype html>\n<html lang="en">\n<head>\n<meta charset="utf-8">\n<title>Page moved</title>\n'
            f'<link rel="canonical" href="{target}">\n<meta name="robots" content="noindex">\n'
            f'<meta http-equiv="refresh" content="0; url={target}">\n</head>\n'
            f'<body><a href="{target}">This page moved.</a></body>\n</html>\n'
        )
        write(site / old / "index.html", page.encode())


def publish_llms(root: Path, target: Path) -> list[str]:
    """Put both files at the root of the site, and report each page of the navigation that the site does not have."""
    for name in (docs_llms.INDEX, docs_llms.FULL):
        write(target / SITE / name, (target / "docs" / name).read_bytes())
    return [
        f"{CONFIG}: the site has no {docs_llms.built_file(page.path)} for the page {page.title!r}"
        for page in docs_llms.navigation(root)
        if not (target / SITE / docs_llms.built_file(page.path)).is_file()
    ]


def problem_types(root: Path) -> set[str]:
    """The type URIs of the registry of problem codes, and those that a crate writes as text."""
    registry = docs_facts.read(root, PROBLEM_CODES)
    base, slugs = PROBLEM_BASE_RE.search(registry), PROBLEM_SLUG_RE.findall(registry)
    if base is None or not slugs:
        raise docs_facts.FactError(f"{PROBLEM_CODES}: found no type URI of a problem to check")
    literal = re.compile(re.escape(base[1]) + r"[a-z0-9][a-z0-9-]*")
    found = {base[1] + slug for slug in slugs}
    for path in root.glob(RUST_SOURCES):
        found.update(literal.findall(path.read_text(encoding="utf-8")))
    return found


def missing_problem_pages(root: Path, site: Path) -> list[str]:
    """Report each problem type URI that is not the address of a page of the site."""
    types = problem_types(root)
    home = docs_llms.project(root)["site_url"].rstrip("/") + "/"
    print(f"problems {len(types)} type URIs compared with the pages of the site")
    return [
        f"{uri}: the site has no page at the address of this problem type"
        for uri in sorted(types)
        if not uri.startswith(home) or not (site / uri.removeprefix(home) / "index.html").is_file()
    ]


def build(root: Path, options: list[str]) -> int:
    """Check, then build the site."""
    if status := check(root):
        return status
    target = stage(root)
    shutil.rmtree(target / SITE, ignore_errors=True)
    result = subprocess.run(["zensical", "build", "--clean", *options], cwd=target, check=False)  # noqa: S603, S607
    if result.returncode:
        return result.returncode
    pages = len(list((target / SITE).rglob("*.html")))
    if not pages:
        print(f"error: zensical wrote no page to {STAGE}/{SITE}", file=sys.stderr)
        return EXIT_NOTHING_CHECKED
    write_redirects(target / SITE)
    if missing := publish_llms(root, target) + missing_problem_pages(root, target / SITE):
        print("\n".join(missing), file=sys.stderr)
        return 1
    shutil.rmtree(root / SITE, ignore_errors=True)
    shutil.move(target / SITE, root / SITE)
    print(f"built    {pages} pages in {SITE}/")
    return 0


def modified(root: Path) -> dict[Path, int]:
    """The modification time of every file that a page can depend on."""
    results = (docs_support_matrix.RESULTS, docs_support_matrix.MUTATION)
    names = (CONFIG, CHANGELOG, docs_facts.CARGO, docs_facts.PLATFORMS, *results)
    files = [root / name for name in names] + [path for path in (root / "docs").rglob("*") if path.is_file()]
    return {path: path.stat().st_mtime_ns for path in files if path.is_file()}


def serve(root: Path) -> int:
    """Serve the copy, and bring it up to date on each change."""
    seen = modified(root)
    with subprocess.Popen(["zensical", "serve"], cwd=stage(root)) as server:  # noqa: S607
        try:
            while server.poll() is None:
                time.sleep(POLL_SECONDS)
                if (now := modified(root)) != seen:
                    seen = now
                    try:
                        stage(root)
                    except (docs_facts.FactError, OSError, tomllib.TOMLDecodeError) as error:
                        print(f"error: {error}", file=sys.stderr)
        except KeyboardInterrupt:
            server.terminate()
    return server.returncode or 0


def main() -> int:
    """Run one command and return the process exit status."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("command", choices=("check", "render", "build", "serve"))
    parser.add_argument("--root", type=Path, default=REPO_ROOT, help="repository tree to use")
    parser.add_argument("--strict", action="store_true", help="fail the site build on a warning")
    arguments = parser.parse_args()
    root = arguments.root.resolve()
    try:
        if arguments.command == "build":
            return build(root, ["--strict"] if arguments.strict else [])
        return {"check": check, "render": render, "serve": serve}[arguments.command](root)
    except docs_facts.FactError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
