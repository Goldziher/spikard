#!/usr/bin/env python3
"""Render the support matrix from the exports, the fixtures, the e2e results and platforms.toml, and check the tiers.

Usage:
    python3 scripts/ci/python/docs_support_matrix.py [--root PATH] collect --reports DIR --commit SHA --date DATE
    python3 scripts/ci/python/docs_support_matrix.py [--root PATH] check

`collect` reads the e2e reports that suite_counts.py kept (see docs_support_results.py) and writes RESULTS. The docs
build shows them, and shows "no result" for a suite without one. It also shows MUTATION, the report of
mutation_check.py, when that file is there. A category whose tests pass without its feature has no green result.

`check` fails when the declared tier of a binding is higher than the matrix shows: a member of the tier's feature set
is not exported, or a fixture category in it has no green result from a suite that drives the binding (ADR 0026, 0034).
The C ABI has no generated suite: its category is green when the C smoke test passed and the suites of the bindings that
call the same exports are green (ADR 0046).

docs_support_matrix.toml says what to look for. The other sources are:
- docs/reference/api-<language>.md, which alef writes from its API model after the exclusions in alef.toml, and the
  files that declare each `App`;
- fixtures/*.json and fixtures/skips.toml;
- crates/spikard-e2e-http/binding-gaps.json, which lists the contract suites and what a binding or its test harness cannot
  do yet;
- platforms.toml, the release data file.

Exit status: 0 when nothing is reported, 1 when something is, 2 when there was nothing to check.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import tomllib
from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path

import docs_facts
import docs_support_results
import mutation_check
from docs_facts import FactError
from docs_support_results import normal

REPO_ROOT = Path(__file__).resolve().parents[3]
DEFINITION = "scripts/ci/python/docs_support_matrix.toml"
RESULTS = "target/support-results.json"
MUTATION = "target/mutation-check.json"
MUTATION_STATUSES = (mutation_check.RED, mutation_check.GREEN, mutation_check.NOT_APPLICABLE, mutation_check.ERROR)
FIXTURES = "fixtures"
SKIPS = f"{FIXTURES}/skips.toml"
GAPS = "crates/spikard-e2e-http/binding-gaps.json"
SMOKE_SOURCE = "crates/spikard-ffi/tests/smoke.c"
CORE = ("crates/spikard/src", "crates/spikard-core/src", "crates/spikard-graphql/src", "crates/spikard-http/src")
REPOSITORY = "https://github.com/Goldziher/spikard"
TIER_1 = 1
# Where the minimum version of a binding is not named after its language. ~keep
MINIMUM_NAMES = docs_facts.README_LANGUAGES | {"kotlin": "kotlin_jvm"}
# What a binding needs besides its language: the label, and the name of the minimum version. ~keep
ALSO_NEEDS = {"elixir": (("Erlang/OTP", "otp"),), "swift": (("macOS", "macos"), ("iOS", "ios"))}
CHECKED_TIERS = (1, 2)
EXIT_NOTHING_CHECKED = 2

# How a language declares a public member of `App`, by file suffix. ~keep
DECLARATIONS = {
    ".py": r"^    (?:async )?def ([a-z]\w*)\(",
    ".ts": r"^  (?:static )?([a-z]\w*)\s*[<(]",
    ".rb": r"^    def ([a-z]\w*)",
    ".php": r"^    public (?:static )?function (\w+)\(",
    ".ex": r"^  def (?:app_)?([a-z]\w*)",
    ".go": r"^func \(\w+ \*(?:Typed)?App\) ([A-Z]\w*)\(",
    ".java": r"^    public (?:static |synchronized |final )*[\w<>\[\], .]+ (\w+)\(",
    ".cs": r"^    public (?:static |async |override )*[\w<>\[\], .]+ (\w+)\(",
    ".kt": r"^(?:    )?(?:public )?(?:suspend )?fun (?:App\.)?(\w+)\(",
    ".h": r"^\w[\w *]* \*?spikard_app_(\w+)\(",
    ".swift": r"^    public (?:static )?func (\w+)",
    ".dart": r"^  [\w<>?]+ (\w+)\(",
    ".zig": r"^    pub fn (\w+)\(",
}
HEADING_RE = re.compile(r"^#### (?:SPIKARD)?(\w+)$")
METHOD_RE = re.compile(r"^###### (?:static )?(\w+)\(")
FIELD_RE = re.compile(r"^\| `(\w+)\??`")

# The entries of `bindings` in platforms.toml that alef.toml names differently. ~keep
NATIVE_LANGUAGES = {"node": "typescript", "c-ffi": "ffi"}
# What a reader calls each kind of registry in platforms.toml. ~keep
CHANNELS = {
    "pypi": "PyPI",
    "npm": "npm",
    "rubygems": "RubyGems",
    "packagist": "Packagist",
    "crates": "crates.io",
    "hex": "Hex",
    "go": "Go modules",
    "maven": "Maven Central",
    "nuget": "NuGet",
    "pub": "pub.dev",
    "github-release": "GitHub release",
    "swift-branch": "SwiftPM",
}
GREEN = re.compile(r"pass(?: \(\d+ of \d+\))?")


@dataclass(frozen=True)
class Suite:
    """One generated e2e suite."""

    language: str
    directory: str
    contract: bool


@dataclass(frozen=True)
class SharedExports:
    """The evidence for a binding without a suite of its own: a smoke test, and the suites that call its exports."""

    smoke: str
    suites: tuple[tuple[str, Suite], ...]
    """The label and the suite of each of those bindings."""


@dataclass(frozen=True)
class Binding:
    """One binding: a column of the matrix."""

    key: str
    label: str
    tier: int
    suite: Suite | None
    exports: frozenset[str]
    shared: SharedExports | None = None


@dataclass(frozen=True)
class Matrix:
    """Everything the page shows, before it is text."""

    features: list[dict]
    bindings: list[Binding]
    fixtures: dict[str, list[str]]
    skips: list[dict]
    gaps: list[dict]
    results: dict
    untested: dict[tuple[str, str], int] = field(default_factory=dict)
    mutation: dict = field(default_factory=dict)
    """The report of the mutation check: its commit, its date, and `status` by language and category."""

    def mutated(self, binding: Binding, category: str) -> str:
        """What the tests of a category did when the feature was removed from the harness."""
        language = binding.suite.language if binding.suite else ""
        return self.verdict(language, category)

    def verdict(self, language: str, category: str) -> str:
        """The mutation verdict for one category of one suite."""
        return self.mutation.get("status", {}).get((language, category), "no result")

    def exported(self, binding: Binding, feature: dict) -> list[str]:
        """The members of a feature that a binding exports."""
        return [
            member
            for member in feature["exports"]
            if any(normal_member(name) in binding.exports for name in member.split("|"))
        ]

    def cell(self, binding: Binding, category: str) -> str:
        """The result of one fixture category for a binding, without the kind of the suite."""
        if binding.shared:
            return self.shared_cell(binding.shared, category)
        if binding.suite is None:
            return "no suite"
        return self.suite_cell(binding.suite, category)

    def shared_cell(self, shared: SharedExports, category: str) -> str:
        """Green if the smoke test passed and every suite over the same exports is green: the least of their passes."""
        smoke = self.results.get("suites", {}).get(shared.smoke)
        if smoke is None:
            return "no result"
        if not smoke["complete"]:
            return "smoke test failed"
        cells = []
        for label, suite in shared.suites:
            cell = self.suite_cell(suite, category)
            if suite.contract or not GREEN.fullmatch(cell):
                return f"{label}: {'contract suite' if suite.contract else cell}"
            cells.append((self.tested(suite, category), cell))
        return min(cells)[1]

    def tested(self, suite: Suite, category: str) -> int:
        """The number of fixtures of a category that a suite tests."""
        return len(self.fixtures[category]) - self.untested.get((suite.language, category), 0)

    def suite_cell(self, suite: Suite, category: str) -> str:
        """The result of one fixture category in one suite."""
        total = len(self.fixtures[category])
        tested = self.tested(suite, category)
        if not tested:
            return "not tested"
        result = self.results.get("suites", {}).get(suite.language)
        if result is None:
            return "no result"
        if failed := result["failed"].get(category):
            return f"{failed} failed"
        if not result["complete"]:
            return "no result"
        if self.verdict(suite.language, category) == mutation_check.GREEN:
            return "passes without the feature"
        return "pass" if tested == total else f"pass ({tested} of {total})"


def normal_member(name: str) -> str:
    """The comparable form of `Type.member`."""
    return ".".join(normal(part) for part in name.split("."))


def app_members(root: Path, binding: str, files: list[str]) -> set[str]:
    """The public members of the `App` of a binding."""
    members = set()
    for places in files:
        name = next((name for name in places.split("|") if (root / name).is_file()), None)
        if name is None:
            raise FactError(f"{DEFINITION}: {binding} declares its App in none of {places.replace('|', ', ')}")
        found = re.findall(DECLARATIONS[Path(name).suffix], docs_facts.read(root, name), re.MULTILINE)
        if not found:
            raise FactError(f"{name}: no member of App found")
        members |= {normal_member(f"App.{member}") for member in found}
    return members


def page_members(root: Path, name: str) -> set[str]:
    """Every type on a reference page, and its methods and fields."""
    members: set[str] = set()
    owner = ""
    for line in docs_facts.read(root, f"docs/reference/{name}").splitlines():
        if heading := HEADING_RE.match(line):
            owner = normal(heading[1])
            members.add(owner)
        elif owner and (member := METHOD_RE.match(line) or FIELD_RE.match(line)):
            # The C page spells a method `spikard_route_builder_cors`. ~keep
            members.add(f"{owner}.{normal(member[1]).removeprefix(f'spikard{owner}')}")
    if not members:
        raise FactError(f"docs/reference/{name}: no type found")
    return members


def load_fixtures(root: Path) -> dict[str, list[str]]:
    """The ids of the fixtures that alef generates tests from, by category."""
    fixtures: dict[str, list[str]] = {}
    for path in sorted((root / FIXTURES).glob("*.json")):
        content = json.loads(path.read_text(encoding="utf-8"))
        for entry in content if isinstance(content, list) and not path.name.startswith("_") else []:
            if entry.get("kind") != "docs_only":
                fixtures.setdefault(entry.get("category") or path.stem, []).append(entry["id"])
    if not fixtures:
        raise FactError(f"{FIXTURES}/ holds no fixture")
    return fixtures


def untested_counts(skips: list[dict], fixtures: dict[str, list[str]]) -> dict[tuple[str, str], int]:
    """The number of fixtures that a suite does not test, by language and category."""
    category_of = {fixture: category for category, ids in fixtures.items() for fixture in ids}
    counts: Counter[tuple[str, str]] = Counter()
    for skip in skips:
        chosen = [category_of[fixture] for fixture in skip.get("fixtures", []) if fixture in category_of]
        whole = skip.get("category", "")
        chosen += [whole] * len(fixtures.get(whole, []))
        counts.update((language, category) for language in skip["languages"] for category in chosen)
    return dict(counts)


def load_mutation(root: Path) -> dict:
    """The report of the mutation check, or nothing when the build has none."""
    path = root / MUTATION
    if not path.is_file():
        return {}
    report = json.loads(path.read_text(encoding="utf-8"))
    try:
        status = {(row["language"], row["category"]): row["status"] for row in report["rows"]}
        commit, date = report["commit"], report["date"]
    except (KeyError, TypeError) as error:
        raise FactError(f"{MUTATION}: is not a report of mutation_check.py") from error
    if unknown := sorted(set(status.values()) - set(MUTATION_STATUSES)):
        raise FactError(f"{MUTATION}: unknown status {', '.join(unknown)}")
    if not status:
        raise FactError(f"{MUTATION}: lists no category")
    return {"commit": commit, "date": date, "status": status}


def shared_exports(key: str, entry: dict, suites: dict[str, Suite]) -> SharedExports | None:
    """The smoke test and the suites that stand for the suite a binding does not have."""
    if "smoke" not in entry:
        return None
    others = entry.get("suites", [])
    if not others or (without := [other for other in others if other not in suites]):
        named = ", ".join(without) if others else "none"
        raise FactError(f"{DEFINITION}: {key} needs `suites` that name bindings with a suite, not {named}")
    return SharedExports(entry["smoke"], tuple((docs_facts.LABELS[other], suites[other]) for other in others))


def load(root: Path) -> Matrix:
    """Read every source."""
    definition = tomllib.loads(docs_facts.read(root, DEFINITION))
    gaps = json.loads(docs_facts.read(root, GAPS))
    skips = tomllib.loads(docs_facts.read(root, SKIPS))["skip"]
    fixtures = load_fixtures(root)
    tiers = docs_facts.language_tiers(root)
    if differ := tiers.keys() ^ definition["bindings"].keys():
        raise FactError(f"{DEFINITION} and {docs_facts.ALEF} do not both list {', '.join(sorted(differ))}")
    suites = {
        key: Suite(language, entry.get("directory", language), language in gaps["contract_suites"])
        for key, entry in definition["bindings"].items()
        if (language := entry.get("suite"))
    }
    bindings = []
    for key, entry in definition["bindings"].items():
        exports = page_members(root, entry["page"]) | app_members(root, key, entry.get("app", []))
        shared = shared_exports(key, entry, suites)
        bindings.append(Binding(key, docs_facts.LABELS[key], tiers[key], suites.get(key), frozenset(exports), shared))
    path = root / RESULTS
    results = json.loads(path.read_text(encoding="utf-8")) if path.is_file() else {}
    return Matrix(
        definition["features"],
        sorted(bindings, key=lambda binding: binding.tier),
        fixtures,
        skips,
        gaps["gaps"],
        results,
        untested_counts(skips, fixtures),
        load_mutation(root),
    )


def definition_problems(root: Path, matrix: Matrix) -> list[str]:
    """Report a fixture category that no feature holds, or two do, and a member that nothing declares."""
    placed = Counter(category for feature in matrix.features for category in feature["categories"])
    problems = [
        f"{DEFINITION}: fixture category {category} belongs to {placed[category]} features, not to 1"
        for category in sorted(matrix.fixtures.keys() | placed.keys())
        if placed[category] != 1 or category not in matrix.fixtures
    ]
    core = "\n".join(
        path.read_text(encoding="utf-8") for directory in CORE for path in sorted((root / directory).rglob("*.rs"))
    )
    declared = {normal(name) for name in re.findall(r"\b(?:fn|struct|enum|trait) (\w+)", core)}
    for feature in matrix.features:
        for member in feature["exports"]:
            names = member.split("|")
            if any(normal_member(name) in binding.exports for name in names for binding in matrix.bindings):
                continue
            if not any(normal(name.rpartition(".")[2]) in declared for name in names):
                problems.append(f"{DEFINITION}: neither a binding nor the core declares {member}")
    return problems


def tier_problems(matrix: Matrix) -> tuple[int, list[str]]:
    """Report everything a declared tier needs and the matrix does not show. Returns the number of cells examined."""
    examined, problems = 0, []
    for binding in matrix.bindings:
        if binding.tier not in CHECKED_TIERS:
            continue
        for feature in matrix.features:
            if binding.tier not in feature["tiers"]:
                continue
            examined += 1 + len(feature["categories"])
            where = f"{binding.label} (Tier {binding.tier}): {feature['name']}"
            if missing := [name for name in feature["exports"] if name not in matrix.exported(binding, feature)]:
                problems.append(f"{where}: does not export {', '.join(missing)}")
            for category in feature["categories"]:
                cell = matrix.cell(binding, category)
                if binding.suite and binding.suite.contract:
                    problems.append(f"{where}: {category} has only a contract suite")
                elif not GREEN.fullmatch(cell):
                    problems.append(f"{where}: {category} has no green result ({cell})")
    return examined, problems


def table(header: list[str], rows: list[list[str]]) -> str:
    """A Markdown table."""
    escaped = [[" ".join(cell.split()).replace("|", "\\|") for cell in row] for row in rows]
    lines = [header, ["---"] * len(header), *escaped]
    return "\n".join(f"| {' | '.join(line)} |" for line in lines)


def install_channel(root: Path, entry: dict, registries: dict, key: str) -> str:
    """The registry and the package name of a binding."""
    registry = registries[entry["registry"]]
    if registry["kind"] == "github-release":
        return f"[{CHANNELS[registry['kind']]}]({REPOSITORY}/releases)"
    name = docs_facts.README_LANGUAGES.get(key, key)
    package = docs_facts.load(root).get(f"package.{name}", registry["packages"][0])
    return f"{CHANNELS[registry['kind']]}: `{package}`"


def runtime_cell(key: str, runtime: str, facts: dict[str, str]) -> str:
    """The oldest versions a binding runs on."""
    own = facts.get(f"minimum.{MINIMUM_NAMES.get(key, key)}")
    also = [f"{label} {facts[f'minimum.{name}']}" for label, name in ALSO_NEEDS.get(key, ())]
    return ", ".join([f"{runtime} {own}" if own else runtime, *also])


def published_version(key: str, tier: int, tag_versioned: frozenset[str]) -> str:
    """What a release from 1.0.0 publishes: the rule of published_versions in scripts/ci/release/tier_versions.py."""
    if tier == TIER_1:
        return "release"
    return "release tag, without a pre-release marker" if key in tag_versioned else "pre-release"


def bindings_table(root: Path, matrix: Matrix) -> str:
    """Tier, runtime, platforms and install channel of every binding, from the release data file."""
    data = tomllib.loads(docs_facts.read(root, docs_facts.PLATFORMS))
    if "languages" not in data:
        raise FactError(f"{docs_facts.PLATFORMS}: has no `languages`, which the support matrix lists")
    facts = docs_facts.load(root)
    tag_versioned = docs_facts.tag_versioned(root)
    tiers = docs_facts.language_tiers(root)
    rows = []
    for binding in matrix.bindings:
        entry = data["languages"].get(binding.key)
        if entry is None:
            raise FactError(f"{docs_facts.PLATFORMS}: `languages` has no {binding.key}")
        natives = entry.get("natives", "")
        built = data["bindings"].get(natives)
        native_tier = tiers.get(NATIVE_LANGUAGES.get(natives, natives), binding.tier)
        if not built and "platforms" not in entry:
            raise FactError(f"{docs_facts.PLATFORMS}: `languages.{binding.key}` names neither natives nor platforms")
        rows.append(
            [
                binding.label,
                str(binding.tier),
                runtime_cell(binding.key, entry["runtime"], facts),
                ", ".join(entry.get("platforms") or target_labels(data["targets"], built, native_tier)),
                install_channel(root, entry, data["registries"], binding.key),
                entry["codegen"],
                published_version(binding.key, binding.tier, tag_versioned),
            ]
        )
    header = ["Binding", "Tier", "Oldest runtime", "Prebuilt for", "Install from", "Code generation"]
    return table([*header, "Published version from 1.0.0"], rows)


def target_labels(targets: dict, built: dict, tier: int) -> list[str]:
    """The platforms a binding is built for: the rule of binding_targets in scripts/ci/release/platforms.py."""
    labels = []
    for triple, target in targets.items():
        default = target["support"] == "required" if tier == TIER_1 else target["primary"]
        if triple in built.get("extra", []) or (default and triple not in built.get("unsupported", {})):
            labels.append(target["label"])
    return labels


def exports_table(matrix: Matrix, tier: int) -> str:
    """Which members of each feature the bindings of a tier export."""
    bindings = [binding for binding in matrix.bindings if binding.tier == tier]
    rows = []
    for feature in matrix.features:
        wanted = len(feature["exports"])
        counts = [len(matrix.exported(binding, feature)) for binding in bindings]
        cells = ["yes" if count == wanted else f"{count} of {wanted}" if count else "no" for count in counts]
        rows.append([feature["name"], ", ".join(map(str, feature["tiers"])) or "none", *cells])
    return table(["Feature", "Needed for tier", *(binding.label for binding in bindings)], rows)


def tests_table(matrix: Matrix, tier: int) -> str:
    """The result of every fixture category for the bindings of a tier."""
    bindings = [binding for binding in matrix.bindings if binding.tier == tier]
    kinds = []
    for binding in bindings:
        suite = binding.suite
        kind = "no suite"
        if binding.shared:
            others = " and ".join(label for label, _ in binding.shared.suites)
            kind = f"[C smoke test, with the {others} suites]({REPOSITORY}/blob/main/{SMOKE_SOURCE})"
        elif suite:
            kind = f"[{'contract' if suite.contract else 'real binding'}]({REPOSITORY}/tree/main/e2e/{suite.directory})"
        kinds.append(kind)
    rows = [["**Kind of suite**", "", "", *kinds]]
    for feature in matrix.features:
        for category in feature["categories"]:
            cells = []
            for binding in bindings:
                prefix = "contract: " if binding.suite and binding.suite.contract else ""
                cells.append(prefix + matrix.cell(binding, category))
            link = f"[{category}]({REPOSITORY}/blob/main/{FIXTURES}/{category}.json)"
            rows.append([link, feature["name"], str(len(matrix.fixtures[category])), *cells])
    return table(["Fixture category", "Feature", "Fixtures", *(binding.label for binding in bindings)], rows)


def mutation_table(matrix: Matrix) -> str:
    """What the mutation check found for every category of the suites that drive their binding."""
    if not matrix.mutation:
        return "This build has no results of the mutation check."
    bindings = [binding for binding in matrix.bindings if binding.suite and not binding.suite.contract]
    rows = [
        [f"`{category}`", *(matrix.mutated(binding, category) for binding in bindings)]
        for feature in matrix.features
        for category in feature["categories"]
    ]
    run = f"commit {commit_link(matrix.mutation['commit'])} of {matrix.mutation['date']}"
    header = ["Fixture category", *(binding.label for binding in bindings)]
    return f"These results are those of {run}.\n\n{table(header, rows)}"


def suite_names(matrix: Matrix, languages: list[str]) -> str:
    """The bindings whose suites have these languages."""
    labels = {binding.suite.language: binding.label for binding in matrix.bindings if binding.suite}
    return ", ".join(labels[language] for language in languages if language in labels)


def gaps_table(matrix: Matrix) -> str:
    """What fails in a real suite, because the binding or the generated test harness cannot do it."""
    rows = []
    for gap in matrix.gaps:
        categories = ", ".join(f"`{category}`" for category in gap["categories"])
        rows.append([f"`{gap['capability']}`", categories, suite_names(matrix, gap["bindings"]), gap["reason"]])
    return table(["Needed by the fixtures", "Fixture categories", "Bindings", "Reason"], rows)


# The values of `how` in skips.toml, which suite_counts.py checks. ~keep
SKIP_EFFECTS = {
    "omitted": "no test",
    "skipped": "skipped at run time",
    "empty": "passes without checking anything",
}


def skips_table(matrix: Matrix) -> str:
    """Every fixture that a suite does not test, and what the suite does with it instead."""
    rows = []
    for skip in matrix.skips:
        # The Rust suite tests the core and is no binding, so suite_names does not know it. ~keep
        names = ["Rust"] if "rust" in skip["languages"] else []
        if suites := ", ".join(filter(None, [*names, suite_names(matrix, skip["languages"])])):
            fixtures = [f"`{fixture}`" for fixture in skip.get("fixtures", [])]
            fixtures += [f"all of `{skip['category']}`"] if "category" in skip else []
            rows.append([", ".join(fixtures), suites, SKIP_EFFECTS[skip["how"]], skip["reason"]])
    return table(["Fixtures", "Suites", "Effect", "Reason"], rows)


def source_line(root: Path, matrix: Matrix) -> str:
    """The commits and dates the page comes from."""
    command = ["git", "-C", str(root), "log", "-1", "--format=%H %cs"]
    commit = subprocess.run(command, capture_output=True, text=True, check=False).stdout.split()  # noqa: S603
    where = f"commit {commit_link(commit[0])} of {commit[1]}" if commit else "a tree without a commit"
    text = f"The tables are generated from {where}."
    if matrix.results:
        run = f"commit {commit_link(matrix.results['commit'])} of {matrix.results['date']}"
        return f"{text} The test results are those of {run}."
    return f"{text} This build has no test results."


def commit_link(commit: str) -> str:
    """A link to a commit on GitHub."""
    return f"[{commit[:9]}]({REPOSITORY}/commit/{commit})"


def variables(root: Path) -> dict[str, str]:
    """The value of every `support` variable that docs/reference/support-matrix.md names."""
    matrix = load(root)
    if problems := definition_problems(root, matrix):
        raise FactError("\n".join(problems))
    values = {
        "support.source": source_line(root, matrix),
        "support.bindings": bindings_table(root, matrix),
        "support.mutation": mutation_table(matrix),
        "support.gaps": gaps_table(matrix),
        "support.skips": skips_table(matrix),
    }
    for tier in sorted({binding.tier for binding in matrix.bindings}):
        values[f"support.exports.{tier}"] = exports_table(matrix, tier)
        values[f"support.tests.{tier}"] = tests_table(matrix, tier)
    return values


def collect(root: Path, reports: Path, commit: str, date: str) -> int:
    """Write the results of one e2e run."""
    categories = load_fixtures(root)
    names = {normal(fixture): category for category, ids in categories.items() for fixture in ids}
    names |= {normal(category): category for category in categories}
    suites = docs_support_results.collect(reports, names)
    output = root / RESULTS
    output.parent.mkdir(parents=True, exist_ok=True)
    content = {"commit": commit, "date": date, "suites": suites}
    output.write_text(json.dumps(content, indent=2) + "\n", encoding="utf-8")
    for language, suite in suites.items():
        print(f"{language}: {'complete' if suite['complete'] else 'incomplete'}, {len(suite['failed'])} red categories")
        for problem in suite["problems"]:
            print(f"  {problem}")
    print(f"wrote the results of {len(suites)} suites to {RESULTS}")
    return 0


def check(root: Path) -> int:
    """Compare every declared tier with the matrix."""
    matrix = load(root)
    problems = definition_problems(root, matrix)
    examined, found = tier_problems(matrix)
    problems += found
    for problem in problems:
        print(problem)
    bindings = sum(binding.tier in CHECKED_TIERS for binding in matrix.bindings)
    print(f"examined {examined} cells of {bindings} Tier 1 and Tier 2 bindings, {len(problems)} problems")
    if not matrix.results:
        print(f"error: {RESULTS} is missing, so no test result was checked", file=sys.stderr)
        return EXIT_NOTHING_CHECKED
    if not examined:
        print("error: found no Tier 1 or Tier 2 binding to check", file=sys.stderr)
        return EXIT_NOTHING_CHECKED
    return 1 if problems else 0


def main() -> int:
    """Run one command and return the process exit status."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--root", type=Path, default=REPO_ROOT, help="repository tree to use")
    commands = parser.add_subparsers(dest="command", required=True)
    collected = commands.add_parser("collect")
    collected.add_argument("--reports", type=Path, required=True, help="directory that E2E_REPORTS named")
    collected.add_argument("--commit", required=True, help="commit the suites ran on")
    collected.add_argument("--date", required=True, help="date of the run")
    commands.add_parser("check")
    arguments = parser.parse_args()
    root = arguments.root.resolve()
    try:
        if arguments.command == "collect":
            return collect(root, arguments.reports, arguments.commit, arguments.date)
        return check(root)
    except (FactError, docs_support_results.ReportError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
