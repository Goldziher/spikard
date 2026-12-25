"""Show that llms.txt follows the navigation, and that llms-full.txt and the READMEs hold only tested programs."""

import re
import sys
import unittest
from pathlib import Path

from test_docs_build import STUB, ZENSICAL, DocsTree

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/ci/python"))
import docs_llms  # noqa: E402

SITE = "https://example.com/test/"
INSTALL_LINE = f"- [Installation]({SITE}getting-started/installation/): Requires Python 3.11."
README = "packages/python/README.md"
OMITTED = "[Code omitted: no tested example backs it yet.]"
MINIMUM_PAGES = 50


class LlmsTests(DocsTree):
    """Build the small tree, then break one source per case."""

    def build(self) -> tuple[int, str]:
        """Build the site with a stub in the place of zensical."""
        self.write("tools/zensical", STUB.format(python=sys.executable))
        (self.root / "tools/zensical").chmod(0o755)
        return self.run_docs("build", path=str(self.root / "tools"))

    def built(self, name: str) -> str:
        """Build the site and read one file at its root."""
        status, output = self.build()
        assert status == 0, output
        return self.read(f"site/{name}")

    def test_index_has_each_page_with_its_first_paragraph(self) -> None:
        """Every page of the navigation has one line, in its section."""
        assert self.built("llms.txt") == (
            "# Test\n\n> A toolkit. Experimental and pre-1.0: APIs change between releases.\n\n"
            f"The guides in one file, with a complete program per Tier 1 language: {SITE}llms-full.txt\n\n"
            f"## Overview\n\n- [Home]({SITE}): Start here.\n\n"
            f"## Getting Started\n\n{INSTALL_LINE}\n\n"
            f"## Guides\n\n- [Auth]({SITE}guides/auth/): Check a key. See install.\n\n"
            f"## Reference\n\n- [Support]({SITE}reference/support-matrix/): No page describes it.\n"
            f"- [Python]({SITE}reference/api-python/): Python API Reference.\n"
        ).replace("No page describes it.", self.support_description())

    def support_description(self) -> str:
        """The first paragraph of the support page is generated, so take it from the built page."""
        return " ".join(self.read("site/reference/support-matrix/index.html").split("\n\n")[1].split())

    def test_navigation_edit_changes_the_index(self) -> None:
        """A new title and a new entry need no other edit."""
        self.replace("zensical.toml", '"Installation" =', '"Set up" =')
        self.replace("zensical.toml", '{ "Auth" =', '{ "Routing" = "guides/routing.md" }, { "Auth" =')
        self.write("docs/guides/routing.md", f"# Routing\n\nMatch a path.\n\n{self.read('docs/guides/routing.md')}")
        text = self.built("llms.txt")
        assert INSTALL_LINE.replace("[Installation]", "[Set up]") in text
        assert f"- [Routing]({SITE}guides/routing/): Match a path.\n- [Auth]" in text

    def test_full_text_has_the_program_of_each_tier_1_language(self) -> None:
        """Each program is the text of its region, and the guides have no include, variable or relative link left."""
        text = self.built("llms-full.txt")
        assert "`examples/python/hello-world/app.py`:\n\n```python\napp = App()\napp.run()\n```\n" in text
        program = "```typescript\nconst app = new App();\nawait app.run();\n```\n"
        assert f"## TypeScript/Node\n\n`examples/typescript/hello-world/app.ts`:\n\n{program}" in text
        assert '=== "Python"\n\n    ```python\n    app = App()\n    app.run()\n    ```\n' in text
        assert f"See [install]({SITE}getting-started/installation/#python)." in text
        assert 'spikard = "0.18.0"' in text
        assert "--8<--" not in text
        assert "{{" not in text

    def test_full_text_leaves_untested_code_out(self) -> None:
        """A block on the list of hand-written blocks gets a note, and a shell block stays."""
        self.append(
            "docs/guides/auth.md", '\n=== "Ruby"\n\n    ```ruby\n    app.imaginary\n    ```\n\n```bash\nls\n```\n'
        )
        status, output = self.build()
        assert status == 1, output
        digest = DocsTreeDigest.of("ruby", "app.imaginary\n")
        self.write("scripts/ci/python/docs_unsourced_blocks.txt", f"docs/guides/auth.md {digest}\n")
        text = self.built("llms-full.txt")
        assert f'=== "Ruby"\n\n    {OMITTED}\n\n```bash\nls\n```\n' in text
        assert "imaginary" not in text

    def test_missing_page_fails(self) -> None:
        """A page of the navigation cannot be left out without a report."""
        self.replace("zensical.toml", '{ "Auth" =', '{ "Gone" = "guides/gone.md" }, { "Auth" =')
        self.assert_reported("the navigation names docs/guides/gone.md, which does not exist")

    def test_page_without_a_paragraph_fails(self) -> None:
        """An entry without a description is reported."""
        self.write("docs/index.md", "# Home\n\n- A list\n")
        self.assert_reported("docs/index.md: has no first paragraph")

    def test_empty_navigation_fails(self) -> None:
        """An index of nothing is not a pass."""
        self.write("zensical.toml", re.sub(r"nav = \[.*\]", "nav = []", ZENSICAL, flags=re.DOTALL))
        status, output = self.run_docs("check")
        assert status == 1, output
        assert "the navigation has no page" in output
        assert "section Guides has no page for llms-full.txt" in output

    def test_tier_1_language_without_a_program_fails(self) -> None:
        """Losing the region of one language is reported."""
        self.replace("zensical.toml", "guides/auth.md", "index.md")
        (self.root / "docs/guides/auth.md").unlink()
        (self.root / "docs/snippets/typescript/hello-world/app.md").unlink()
        self.write("examples/typescript/hello-world/app.ts", "const app = new App();\n")
        self.replace("alef.toml", 'snippets = { quickstart = "hello-world/app.md" }\n', "")
        self.replace("docs/guides/examples.md", '--8<-- "snippets/typescript/hello-world/app.md"\n', "")
        status, output = self.run_docs("check")
        assert status == 1, output
        assert "Tier 1 language typescript has no example region for hello-world/app.md" in output, output
        # The agent skill shows the same program, so its marker and its topic are reported too. ~keep
        assert "\n3 problems\n" in output, output

    def test_typed_version_in_the_configuration_fails(self) -> None:
        """A title or the description of the site cannot name a release."""
        for old, new in (('"Auth"', '"Auth in 0.17.2"'), ('"A toolkit"', '"A toolkit at v0.18.0"')):
            with self.subTest(new=new):
                self.replace("zensical.toml", old, new)
                self.assert_reported("llms.txt: typed version in the line")
                self.replace("zensical.toml", new, old)

    def test_migration_guide_can_name_a_release(self) -> None:
        """The first paragraph of a guide about releases is its description, and no other entry gets the exemption."""
        self.write("docs/migration/v0.16-to-v0.17.md", "# Guide\n\nv0.17.2 changes the errors of v0.16.1.\n")
        self.replace("zensical.toml", '{ "Auth" =', '{ "Upgrade" = "migration/v0.16-to-v0.17.md" }, { "Auth" =')
        status, output = self.run_docs("check")
        assert status == 0, output
        self.replace("zensical.toml", '"Auth"', '"Auth after migration/0.17.2"')
        self.assert_reported("llms.txt: typed version in the line '- [Auth after")

    def test_hand_written_copy_fails(self) -> None:
        """The build output has no second source."""
        self.write("docs/llms.txt", "# Test\n")
        self.assert_reported("docs/llms.txt: is written by the build")

    def test_page_that_the_site_lacks_fails_the_build(self) -> None:
        """An address in llms.txt that leads nowhere stops the build."""
        self.write("tools/zensical", STUB.format(python=sys.executable).replace('rglob("*.md")', 'glob("r*/*.md")'))
        (self.root / "tools/zensical").chmod(0o755)
        status, output = self.run_docs("build", path=str(self.root / "tools"))
        assert status == 1, output
        assert "the site has no guides/auth/index.html for the page 'Auth'" in output
        assert not (self.root / "site").exists()

    def test_readme_shows_the_program_of_its_language(self) -> None:
        """The configuration and the generated README are both checked."""
        status, output = self.run_docs("check")
        assert status == 0, output
        assert "readmes  2 compared" in output
        self.replace(README, "app.run()", "app.run(1)")
        self.assert_reported(f"{README}: does not contain docs/snippets/python/hello-world/app.md")
        self.replace("alef.toml", ', quickstart = "hello-world/app.md"', "")
        self.assert_reported('the python README needs snippets.quickstart = "hello-world/app.md"')


class DocsTreeDigest:
    """The entry of one hand-written block."""

    @staticmethod
    def of(language: str, code: str) -> str:
        """The digest that the list of hand-written blocks holds."""
        return docs_llms.docs_regions.CodeBlock(language, "", code, 1).digest


class RepositoryTests(unittest.TestCase):
    """The navigation and the templates of this repository."""

    def test_navigation_is_read_completely(self) -> None:
        """The pages match a plain search of the configuration, so no level of nesting is lost."""
        text = (ROOT / "zensical.toml").read_text(encoding="utf-8")
        expected = re.findall(r'"\s*=\s*"([^"]+\.md)"', text)
        pages = [page.path for page in docs_llms.navigation(ROOT)]
        assert len(pages) > MINIMUM_PAGES
        assert pages == expected

    def test_address_of_each_kind_of_file(self) -> None:
        """Only a page called index loses its name."""
        for path, expected in {
            "index.md": SITE,
            "guides/index.md": f"{SITE}guides/",
            "adr-index.md": f"{SITE}adr-index/",
            "assets/logo.svg": f"{SITE}assets/logo.svg",
        }.items():
            with self.subTest(path=path):
                assert docs_llms.address(SITE, path) == expected

    def test_description_skips_what_is_not_prose(self) -> None:
        """Admonitions, comments and code before the paragraph are not the description."""
        text = '# A\n\n!!! warning "B"\n    C.\n\n<!-- d -->\n\n```text\n\nE.\n\n```\n\nThe [link](x.md) and\n`code`.\n'
        assert docs_llms.describe(text) == "The link and `code`."
        assert docs_llms.describe(f"---\nstatus: proposed\n---\n\n{text}") == "Decision record, proposed."

    def test_templates_do_not_send_readers_to_the_repository_for_examples(self) -> None:
        """A package without an example links the support matrix."""
        templates = sorted((ROOT / "templates/readme").glob("*.md"))
        assert templates
        for template in templates:
            text = " ".join(template.read_text(encoding="utf-8").split())
            assert "for usage examples" not in text, template
        assert "no tested example yet. The [support matrix]" in (
            ROOT / "templates/readme/language_package.md"
        ).read_text(encoding="utf-8")


if __name__ == "__main__":
    unittest.main()
