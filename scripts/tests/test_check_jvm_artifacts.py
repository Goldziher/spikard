"""Tests for the checks of the JVM artifacts."""

from __future__ import annotations

import contextlib
import io
import struct
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

import check_jvm_artifacts as gate  # noqa: E402

JDK_25 = (69, 0)


class CheckJvmArtifactsTest(unittest.TestCase):
    """Every rule fails on a broken input and passes on a correct one."""

    def setUp(self) -> None:
        """Create a project that states the baseline."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.write("packages/java/pom.xml", "<maven.compiler.release>25</maven.compiler.release>")

    def write(self, name: str, content: str) -> None:
        """Write one file of the project."""
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")

    def jar(self, name: str, classes: dict[str, tuple[int, int]]) -> str:
        """Write a jar whose classes have the given major and minor versions."""
        path = self.root / name
        with zipfile.ZipFile(path, "w") as archive:
            archive.writestr("META-INF/MANIFEST.MF", "Manifest-Version: 1.0\n")
            for entry, (major, minor) in classes.items():
                archive.writestr(entry, struct.pack(">IHH", 0xCAFEBABE, minor, major) + b"rest")
        return str(path)

    def run_gate(self, *arguments: str) -> tuple[int, str]:
        """Run the script and return its exit code and output."""
        output = io.StringIO()
        with contextlib.redirect_stdout(output), contextlib.redirect_stderr(output):
            code = gate.main(["--root", str(self.root), *arguments])
        return code, output.getvalue()

    def test_disjoint_jars_of_the_baseline_pass(self) -> None:
        """Disjoint jars of the baseline pass."""
        java = self.jar("java.jar", {"dev/spikard/App.class": JDK_25})
        kotlin = self.jar("kotlin.jar", {"dev/spikard/AppKt.class": JDK_25})
        result = self.run_gate("--java", java, "--kotlin", kotlin)
        assert result == (0, "2 classes examined, 0 problems\n")

    def test_a_class_in_both_jars_fails(self) -> None:
        """A class in both jars fails."""
        java = self.jar("java.jar", {"dev/spikard/App.class": JDK_25})
        kotlin = self.jar("kotlin.jar", {"dev/spikard/App.class": JDK_25})
        code, output = self.run_gate("--java", java, "--kotlin", kotlin)
        assert code == 1
        assert "dev/spikard/App.class is also in" in output

    def test_a_preview_or_another_major_version_fails(self) -> None:
        """A preview or another major version fails."""
        for major, minor in ((69, 65535), (65, 0)):
            with self.subTest(major=major, minor=minor):
                java = self.jar("java.jar", {"dev/spikard/App.class": (major, minor)})
                code, output = self.run_gate("--java", java)
                assert code == 1
                assert f"has class file version {major}.{minor}, expected 69.0" in output

    def test_a_jar_without_classes_fails(self) -> None:
        """A jar without classes fails."""
        code, output = self.run_gate("--java", self.jar("java.jar", {}))
        assert code == 1
        assert "holds no class" in output


if __name__ == "__main__":
    unittest.main()
