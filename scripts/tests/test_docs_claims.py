"""Show that the docs claims check passes on the committed pages and fails on each false claim."""

import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/ci/python/docs_claims_check.py"
BLOB = "https://github.com/Goldziher/spikard/blob/main"
PINNED = f"https://github.com/tokio-rs/axum/blob/{'a' * 40}/README.md"
TIER = "partials/tier.md.jinja"
# Lower bounds, a little under the committed counts, so a pattern that stops matching fails the test. ~keep
MINIMUM_COUNTS = {
    "cited paths": 14,
    "features": 40,
    "roadmap rows": 45,
    "sourced statements": 20,
    "crates outside the stable set": 5,
    "generated binding READMEs": 15,
    "statements about gRPC or GraphQL": 60,
}
NOTICE = '!!! warning "Rust-only preview"\n    No language binding has GraphQL handlers.\n'
ISSUE = "[#1](https://github.com/Goldziher/spikard/issues/1)"


class DocsClaimsTests(unittest.TestCase):
    """Build a minimal tree that passes, then break one claim per case."""

    def setUp(self) -> None:
        """Write valid pages and the files they cite."""
        directory = tempfile.TemporaryDirectory(prefix="docs-claims-")
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.write("crates/spikard-node/package.json", "{}")
        self.write("crates/spikard-http/tests/routing.rs", "")
        self.write("packages/python/pyproject.toml", "")
        self.write("docs/adr/0027.md", "# Policy\n\n## The rule\n")
        self.write(
            "docs/concepts/versioning.md", "Node: `crates/spikard-node/package.json`. [ADR](../adr/0027.md#the-rule)\n"
        )
        self.write("docs/features.md", f"- Routing: [test]({BLOB}/crates/spikard-http/tests/routing.rs)\n")
        self.write(
            "docs/roadmap.md",
            f"[ADR](adr/0027.md)\n\n| Item | Status | Tracking |\n| --- | --- | --- |\n| Cache | Planned | {ISSUE} |\n",
        )
        self.write(
            "docs/comparison.md",
            "[Features](features.md)\n\n| | Spikard | Axum | Hono |\n| --- | --- | --- | --- |\n"
            f"| Language | Rust | Rust ([README]({PINNED})) | — |\n",
        )
        self.write("docs/index.md", "Experimental.\n")
        self.write("docs/guides/deployment.md", "Not recommended for production.\n")
        self.write("README.md", "# Title\n")
        self.write("docs/guides/graphql.md", f"# GraphQL\n\n{NOTICE}\nThe handler runs a GraphQL query.\n")
        self.write("crates/spikard-codegen/Cargo.toml", '[package]\nname = "spikard-codegen"\n')
        self.write("crates/spikard-codegen/README.md", "> [!IMPORTANT]\n> **Internal crate.** No promise.\n")
        self.write("alef.toml", '[[crates]]\n[crates.readme.languages.python]\ntier = 1\ntemplate = "python.md"\n')
        self.write("templates/readme/python.md", f"{{% include '{TIER}' %}}\n")
        self.write(f"templates/readme/{TIER}", "{% if tier == 1 %}\n> Tier 1\n{% endif %}\n")

    def write(self, name: str, text: str) -> None:
        """Write one file of the fixture tree."""
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def append(self, name: str, text: str) -> None:
        """Append to one file of the fixture tree."""
        self.write(name, (self.root / name).read_text(encoding="utf-8") + text)

    def check(self, root: Path) -> tuple[int, str]:
        """Run the check over a tree."""
        result = subprocess.run(  # noqa: S603
            [sys.executable, str(SCRIPT), "--root", str(root)], capture_output=True, text=True, check=False
        )
        return result.returncode, result.stdout + result.stderr

    def assert_reported(self, message: str) -> None:
        """Require a failure that carries exactly one problem, the intended one."""
        code, output = self.check(self.root)
        assert code == 1, output
        assert message in output
        assert "\n1 problems\n" in output

    def test_committed_pages_pass(self) -> None:
        """The real pages hold, and the check examined at least the claims it is known to find."""
        code, output = self.check(ROOT)
        assert code == 0, output
        assert "\n0 problems\n" in output
        for noun, minimum in MINIMUM_COUNTS.items():
            with self.subTest(noun=noun):
                count = re.search(rf"\b(\d+) {noun}\b", output)
                assert count, output
                assert int(count.group(1)) >= minimum, output

    def test_valid_tree_passes(self) -> None:
        """The fixture tree is valid before a case breaks it."""
        code, output = self.check(self.root)
        assert code == 0, output

    def test_missing_cited_path_fails(self) -> None:
        """The manifest path the old versioning page cited is reported."""
        self.append("docs/concepts/versioning.md", "- `packages/typescript/package.json`\n")
        self.assert_reported("cited path does not exist: packages/typescript/package.json")

    def test_missing_cited_path_without_an_existing_directory_fails(self) -> None:
        """A path is reported when even its top-level directory, or a root file, does not exist."""
        page = (self.root / "docs/concepts/versioning.md").read_text(encoding="utf-8")
        for path in ("bindings/node/package.json", "crate/spikard/Cargo.toml", "Cargoo.toml", "crates/nope", "gone/"):
            with self.subTest(path=path):
                self.write("docs/concepts/versioning.md", f"{page}\nSee `{path}`.\n")
                self.assert_reported(f"cited path does not exist: {path}")

    def test_code_that_is_not_a_path_is_ignored(self) -> None:
        """Commands, identifiers and the generated-project file are not repository paths."""
        self.append(
            "docs/concepts/versioning.md",
            "`mise run docs:check`, `spikard.toml`, `#[non_exhaustive]`, `unstable-*`, `https://semver.org/x`\n",
        )
        code, output = self.check(self.root)
        assert code == 0, output

    def test_missing_link_target_fails(self) -> None:
        """A dead relative link is reported."""
        self.append("docs/concepts/versioning.md", "[gone](../adr/9999.md)\n")
        self.assert_reported("link target does not exist: ../adr/9999.md")

    def test_missing_anchor_fails(self) -> None:
        """A link to a heading that does not exist is reported."""
        self.append("docs/concepts/versioning.md", "[gone](../adr/0027.md#no-such-rule)\n")
        self.assert_reported("link anchor does not exist: ../adr/0027.md#no-such-rule")

    def test_feature_without_evidence_fails(self) -> None:
        """A feature with no link is reported."""
        self.append("docs/features.md", "- Auto-reload\n")
        self.assert_reported("no test, example, guide or reference link: Auto-reload")

    def test_feature_with_issue_link_only_fails(self) -> None:
        """An issue is not evidence that a feature works."""
        self.append("docs/features.md", f"- Auto-reload: {ISSUE}\n")
        self.assert_reported("no test, example, guide or reference link: Auto-reload")

    def test_roadmap_row_without_status_fails(self) -> None:
        """A row with no status is reported."""
        self.append("docs/roadmap.md", f"| Storage | Soon | {ISSUE} |\n")
        self.assert_reported("no status: Storage")

    def test_roadmap_row_without_issue_fails(self) -> None:
        """A row with no issue link is reported."""
        self.append("docs/roadmap.md", "| Storage | Planned | none |\n")
        self.assert_reported("no issue link: Storage")

    def test_shipped_crate_that_does_not_exist_fails(self) -> None:
        """A shipped row that names an absent crate is reported."""
        self.append("docs/roadmap.md", f"| `spikard-storage` | Shipped | {ISSUE} |\n")
        self.assert_reported("shipped crate does not exist: spikard-storage")

    def test_comparison_statement_without_source_fails(self) -> None:
        """A statement about another framework needs a source."""
        self.append("docs/comparison.md", "| WebSocket | No | Yes | — |\n")
        self.assert_reported("no source pinned to a commit: WebSocket: Yes")

    def test_comparison_source_on_a_branch_fails(self) -> None:
        """A source that can change after it was read is reported."""
        self.append(
            "docs/comparison.md",
            "| WebSocket | No | Yes ([docs](https://github.com/tokio-rs/axum/blob/main/README.md)) | — |\n",
        )
        self.assert_reported("no source pinned to a commit: WebSocket")

    def test_comparison_performance_number_fails(self) -> None:
        """Each common form of a performance number is reported."""
        page = (self.root / "docs/comparison.md").read_text(encoding="utf-8")
        for claim in (
            "120,000 req/s",
            "50k requests per second",
            "1.5 ms",
            "14 kB",
            "30%",
            "2x faster",
            "3 times faster",
        ):
            with self.subTest(claim=claim):
                self.write("docs/comparison.md", f"{page}\nSpikard: {claim}.\n")
                self.assert_reported("performance number")

    def test_crate_readme_without_notice_fails(self) -> None:
        """A crate outside the stable set that does not say so is reported."""
        self.write("crates/spikard-codegen/README.md", "# spikard-codegen\n")
        self.assert_reported("crates/spikard-codegen/README.md: no preview or internal notice")

    def test_crate_without_readme_fails(self) -> None:
        """A crate outside the stable set needs a README, unless its manifest declares that it has none."""
        self.write("crates/spikard-new/Cargo.toml", '[package]\nname = "spikard-new"\n')
        self.assert_reported("crates/spikard-new: no README with a preview or internal notice")
        self.write("crates/spikard-new/Cargo.toml", '[package]\nname = "spikard-new"\nreadme = false\n')
        code, output = self.check(self.root)
        assert code == 0, output

    def test_readme_template_without_tier_fails(self) -> None:
        """A binding README template that leaves the tier notice out is reported."""
        self.write("templates/readme/python.md", "# Python\n")
        self.assert_reported("templates/readme/python.md: does not include partials/tier.md.jinja, needed for python")

    def test_language_without_tier_fails(self) -> None:
        """A binding without a tier, or with one that the notice has no text for, is reported."""
        before = (self.root / "alef.toml").read_text(encoding="utf-8")
        self.append("alef.toml", '[crates.readme.languages.ruby]\ntemplate = "python.md"\n')
        self.assert_reported("alef.toml: the ruby README has no `tier`")
        self.write("alef.toml", f'{before}[crates.readme.languages.zig]\ntier = 3\ntemplate = "python.md"\n')
        self.assert_reported("templates/readme/partials/tier.md.jinja: has no text for tier 3, needed for zig")

    def test_production_claim_fails(self) -> None:
        """A page that calls the project ready for production is reported."""
        self.append("docs/index.md", "Spikard is production-ready.\n")
        self.assert_reported("docs/index.md: claims readiness for production: production-ready")

    def test_unlabelled_preview_fails(self) -> None:
        """A page or README template that offers gRPC or GraphQL without the label is reported."""
        for page in ("README.md", "docs/index.md", "templates/readme/python.md"):
            text = (self.root / page).read_text(encoding="utf-8")
            for claim in (
                "- **GraphQL** — query execution, introspection",
                "| **Protocols** | GraphQL endpoints |",
                "The server also serves\ngRPC.",
                "Generate the types and serve gRPC methods.",
                "- **gRPC** support",
                "GraphQL is available.",
                "Your gRPC services cannot be slower than this.",
            ):
                with self.subTest(page=page, claim=claim):
                    self.write(page, f"{text}\n{claim}\n")
                    self.assert_reported(
                        f"{page}: does not say that gRPC and GraphQL are previews in the Rust crates only"
                    )
            self.write(page, text)

    def test_binding_with_preview_handlers_fails(self) -> None:
        """A page about the protocol cannot give its handlers to a binding, not even below the notice."""
        page = (self.root / "docs/guides/graphql.md").read_text(encoding="utf-8")
        for claim in (
            "Register a GraphQL handler in Python.",
            "gRPC streaming works across all bindings.",
            "gRPC works in every binding.",
            "- Native gRPC support in Python",
            "GraphQL is available in Python, Ruby and PHP.",
            "Python GraphQL resolvers run on the event loop.",
            "gRPC services in Python call your class.",
            "The Python GraphQL handler, unlike the planned Ruby one, runs queries.",
            "Python programs cannot fail when they use gRPC.",
        ):
            with self.subTest(claim=claim):
                self.write("docs/guides/graphql.md", f"{page}\n{claim}\n")
                self.assert_reported("docs/guides/graphql.md: gives a language binding gRPC or GraphQL handlers")

    def test_preview_page_without_notice_fails(self) -> None:
        """A guide about a preview protocol opens with the notice."""
        self.write("docs/guides/grpc-start.md", "# gRPC\n\nInstall the tools.\n")
        self.assert_reported('docs/guides/grpc-start.md: no "Rust-only preview" notice')

    def test_grpc_notice_without_the_feature_fails(self) -> None:
        """The notice of a gRPC page names the Cargo feature, and a mention further down does not count."""
        self.write("docs/guides/grpc-start.md", f"# gRPC\n\n{NOTICE}\nTurn on `unstable-grpc`.\n")
        self.assert_reported("docs/guides/grpc-start.md: the preview notice does not name the feature `unstable-grpc`")
        named = NOTICE.replace("GraphQL handlers.", "gRPC handlers.\n    Turn on `unstable-grpc`.")
        self.write("docs/guides/grpc-start.md", f"# gRPC\n\n{named}\nInstall the tools.\n")
        code, output = self.check(self.root)
        assert code == 0, output

    def test_denied_preview_fails(self) -> None:
        """A page that says the Rust crates cannot serve the protocols is out of date, also below the notice."""
        for page in ("docs/index.md", "docs/guides/graphql.md"):
            text = (self.root / page).read_text(encoding="utf-8")
            for claim in (
                "No package can serve a gRPC method yet.",
                "Spikard cannot serve gRPC methods yet.",
                "gRPC is planned as a second preview in the Rust crates only.",
            ):
                with self.subTest(page=page, claim=claim):
                    self.write(page, f"{text}\n{claim}\n")
                    self.assert_reported(f"{page}: says that the Rust crates do not serve gRPC or GraphQL")
            self.write(page, text)

    def test_labelled_preview_and_code_generation_pass(self) -> None:
        """A label, a denial, a plan, and what the generators do are not claims."""
        self.append(
            "docs/index.md",
            "\nServe GraphQL in the Rust crates only. No binding serves gRPC. Python cannot serve GraphQL.\n"
            "Ruby has no GraphQL handlers. PHP does not run GraphQL queries.\n\n"
            "- Types and resolver stubs from GraphQL SDL, for Python\n"
            "- Generate gRPC handlers for Ruby\n\n"
            "| Item | Status |\n| --- | --- |\n| gRPC handlers in Python | Planned |\n\n"
            "```text\nGraphQL server in Python\n```\n",
        )
        code, output = self.check(self.root)
        assert code == 0, output

    def test_code_generation_guide_needs_no_label(self) -> None:
        """The guide about generated code can name both protocols, but cannot give their handlers to a binding."""
        page = "docs/guides/code-generation.md"
        generated = (
            "# Code generation\n\n- **GraphQL**: APIs with resolvers\n\n"
            "For Python, `types` writes an enum for each GraphQL enum.\n\n"
            "| Language | Protocol | Missing names |\n| --- | --- | --- |\n| Elixir | GraphQL | `Spikard.Router` |\n"
        )
        self.write(page, generated)
        code, output = self.check(self.root)
        assert code == 0, output
        for claim in ("Python serves the GraphQL API.", "Ruby has GraphQL resolvers."):
            with self.subTest(claim=claim):
                self.write(page, f"{generated}\n{claim}\n")
                self.assert_reported(f"{page}: gives a language binding gRPC or GraphQL handlers")

    def test_comparison_without_statements_fails(self) -> None:
        """A comparison page without a table exits with its own status."""
        self.write("docs/comparison.md", "[Features](features.md)\n")
        code, output = self.check(self.root)
        assert code == 2, output

    def test_page_with_nothing_to_check_fails(self) -> None:
        """A page without a single feature exits with its own status."""
        self.write("docs/features.md", "[ADR](adr/0027.md)\n")
        code, output = self.check(self.root)
        assert code == 2, output
        assert "a page had nothing to check" in output


if __name__ == "__main__":
    unittest.main()
