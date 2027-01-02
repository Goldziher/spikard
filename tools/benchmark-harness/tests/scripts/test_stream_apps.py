"""Check the list of stream apps against the generated benchmark apps. It starts no app."""

import json
import unittest
from pathlib import Path

HARNESS = Path(__file__).resolve().parents[2]
BENCH = HARNESS.parents[1] / "e2e" / "bench"


def apps(path: Path) -> dict[str, dict]:
    return {app["language"]: app for app in json.loads(path.read_text(encoding="utf-8"))["apps"]}


class StreamApps(unittest.TestCase):
    def test_every_benchmarked_language_has_a_stream_app(self) -> None:
        self.assertEqual(set(apps(HARNESS / "stream-apps.json")), set(apps(BENCH / "apps.json")))

    def test_binding_apps_run_where_the_generated_app_is_built(self) -> None:
        streams = apps(HARNESS / "stream-apps.json")
        for language, generated in apps(BENCH / "apps.json").items():
            if language == "rust":
                continue
            with self.subTest(language=language):
                app = streams[language]
                directory = (HARNESS / app["directory"]).resolve()
                self.assertEqual(directory, BENCH / generated["directory"])
                self.assertTrue((directory / app["command"][-1]).is_file())
                for key in ("workers", "package", "tool_versions", "cold_import"):
                    self.assertEqual(app[key], generated[key], key)


if __name__ == "__main__":
    unittest.main()
