"""Check that GitHub refuses to move or delete a published tag.

usage: tag_protection.py OWNER/REPOSITORY

tag_ruleset.json is the ruleset a maintainer creates once: see docs/contributing/releasing.md. The rules can be split over
several rulesets. One counts only when it is active and excludes no tag. GitHub shows the list of people who can bypass
a ruleset to administrators only, so this does not check it.

Exits 1 when a tag pattern lacks a rule and when GitHub does not answer. release_plan.py runs the same check on a tag push.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

import verify_registries

RULESET = Path(__file__).with_name("tag_ruleset.json")
ALL_TAGS = "~ALL"


def required_rules() -> set[tuple[str, str]]:
    """Every pair of a tag pattern and a rule in tag_ruleset.json."""
    wanted = json.loads(RULESET.read_text(encoding="utf-8"))
    patterns = wanted["conditions"]["ref_name"]["include"]
    return {(pattern, rule["type"]) for pattern in patterns for rule in wanted["rules"]}


def missing_rules(get: verify_registries.Fetch, repository: str) -> list[str]:
    """`rule of pattern` for each required rule that no active ruleset of the repository has."""
    base = f"{verify_registries.GITHUB_API}/repos/{repository}/rulesets"
    missing = required_rules()
    for entry in verify_registries.fetch_json(get, f"{base}?per_page=100") or []:
        if entry["target"] != "tag" or entry["enforcement"] != "active":
            continue
        # The list leaves out the conditions and the rules. ~keep
        ruleset = verify_registries.fetch_json(get, f"{base}/{entry['id']}") or {}
        names = ruleset.get("conditions", {}).get("ref_name", {})
        if names.get("exclude"):
            continue
        included, rules = names.get("include", []), {rule["type"] for rule in ruleset.get("rules", [])}
        missing = {
            (pattern, rule)
            for pattern, rule in missing
            if rule not in rules or not {pattern, ALL_TAGS}.intersection(included)
        }
    return [f"{rule} of {pattern}" for pattern, rule in sorted(missing)]


def main(argv: list[str]) -> int:
    """Check one repository."""
    if len(argv) != 1:
        print("::error::expected OWNER/REPOSITORY", file=sys.stderr)
        return 1
    try:
        missing = missing_rules(verify_registries.fetch, argv[0])
    except verify_registries.RegistryError as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    for rule in missing:
        print(f"::error::no tag ruleset forbids the {rule}", file=sys.stderr)
    print(f"checked {len(required_rules())} rules, {len(missing)} missing")
    return 1 if missing else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
