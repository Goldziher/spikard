"""Tests for the checks on the C ABI header and for the runner of the C smoke test."""

from __future__ import annotations

import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from functools import partial
from pathlib import Path
from typing import TYPE_CHECKING
from unittest import mock

if TYPE_CHECKING:
    from collections.abc import Callable

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

import check_ffi as gate  # noqa: E402

GOOD_HEADER = """\
#ifndef SPIKARD_H
#define SPIKARD_H
/* Forward declarations; spikard_comment_free(SpikardHandle handle); is only a comment. */
typedef struct SPIKARDFailure SPIKARDFailure;
typedef uint64_t SPIKARDRouteBuilder;
SpikardHandle spikard_app_new(void);
SpikardHandle spikard_app_config(SpikardHandle owner,
                                 SpikardHandle config);
int32_t spikard_app_get(SpikardHandle owner,
                        char *(*callback)(void*, const char*),
                        const char *path);
void spikard_app_free(SpikardHandle handle);
char *spikard_failure_type(const struct SPIKARDFailure *error);
void spikard_failure_type_free(char *value);
#endif  /* SPIKARD_H */
"""

# Writes the header the test left in `next.h`, as build.rs does for the paths listed in `copies`. ~keep
FAKE_CARGO = """#!{python}
import os, pathlib, sys
here = pathlib.Path(__file__).parent
assert sys.argv[1:] == ["build", "--locked", "-p", "spikard-ffi"]
assert os.environ["ALEF_EXPORT_GENERATED_HEADERS"] == "1"
for copy in (here / "copies").read_text().split():
    temporary = pathlib.Path(copy + ".tmp")
    temporary.write_text((here / "next.h").read_text())
    temporary.replace(copy)
raise SystemExit(int((here / "status").read_text()))
"""

FAKE_COMPILER = """#!{python}
import pathlib, sys
here = pathlib.Path(__file__).parent
status = int((here / "status").read_text())
if status == 0:
    program = pathlib.Path(sys.argv[sys.argv.index("-o") + 1])
    program.write_text((here / "program").read_text())
    program.chmod(0o755)
raise SystemExit(status)
"""


def write_tool(directory: Path, name: str, source: str) -> Path:
    """Write an executable Python script."""
    directory.mkdir(parents=True, exist_ok=True)
    tool = directory / name
    tool.write_text(source.format(python=sys.executable), encoding="utf-8")
    tool.chmod(0o755)
    return tool


def error_of(check: Callable[[], object]) -> str:
    """Return the message of the CheckError that a check raises, or an empty text when it raises none."""
    try:
        check()
    except gate.CheckError as error:
        return str(error)
    return ""


class HeaderTests(unittest.TestCase):
    """Apply the rules to sample headers."""

    def check(self, text: str) -> tuple[int, str]:
        """Check a header and return the exit status and the output."""
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "spikard.h"
            path.write_text(text, encoding="utf-8")
            output = io.StringIO()
            with redirect_stdout(output):
                status = gate.check_header(path)
        return status, output.getvalue()

    def test_a_clean_header_passes_and_the_count_is_printed(self) -> None:
        """A clean header passes and the count is printed."""
        status, output = self.check(GOOD_HEADER)
        assert status == 0
        assert "6 functions, 2 `_free` functions, 0 problems" in output

    def test_a_free_function_without_a_constructor_fails(self) -> None:
        """A free function without a constructor fails."""
        for removed in ("SpikardHandle spikard_app_new(void);", "char *spikard_failure_type("):
            with self.subTest(removed=removed):
                status, output = self.check(GOOD_HEADER.replace(removed, removed.replace("spikard_", "spikard_no_")))
                assert status == 1
                assert output.count("no-constructor:") == 1

    def test_a_function_that_takes_a_handle_is_no_constructor(self) -> None:
        """A function that takes a handle is no constructor."""
        header = GOOD_HEADER.replace("spikard_app_new(void)", "spikard_app_copy(SpikardHandle handle)")
        status, output = self.check(header)
        assert status == 1
        assert "no-constructor: spikard_app_free" in output

    def test_a_getter_that_documents_the_free_function_creates_the_type(self) -> None:
        """A getter that documents the `_free` function creates the type."""
        getter = (
            "/**\n * It must be freed with `spikard_mode_free`.\n */\n"
            "SpikardHandle spikard_config_mode(SpikardHandle handle);\n"
            "void spikard_mode_free(SpikardHandle handle);\n#endif"
        )
        status, output = self.check(GOOD_HEADER.replace("#endif", getter))
        assert status == 0, output

        for changed in (
            getter.replace("`spikard_mode_free`", "`spikard_other_free`"),
            getter.replace("SpikardHandle spikard_config_mode", "int32_t spikard_config_mode"),
            getter.replace("SpikardHandle spikard_config_mode", "/** Other. */\nSpikardHandle spikard_config_mode"),
        ):
            with self.subTest(getter=changed):
                status, output = self.check(GOOD_HEADER.replace("#endif", changed))
                assert status == 1
                assert "no-constructor: spikard_mode_free" in output

    def test_an_unused_struct_declaration_fails(self) -> None:
        """An unused struct declaration fails."""
        unused = "typedef struct SPIKARDApp SPIKARDApp;\n"
        status, output = self.check(GOOD_HEADER.replace("typedef uint64_t", unused + "typedef uint64_t"))
        assert status == 1
        assert "unused-declaration: struct SPIKARDApp" in output

    def test_a_header_without_free_functions_is_an_error(self) -> None:
        """A header without free functions is an error."""
        for text in ("", "SpikardHandle spikard_app_new(void);\n"):
            with self.subTest(text=text):
                assert "no `_free` function" in error_of(partial(self.check, text))


class DriftTests(unittest.TestCase):
    """Compare the committed copies in a repository whose cargo is a stub."""

    def setUp(self) -> None:
        """Create the stubs."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name) / "repository"
        self.tools = Path(directory.name) / "tools"
        write_tool(self.tools, "cargo", FAKE_CARGO)
        self.cargo_does()
        for path in (*gate.HEADER_COPIES, gate.CRATE / "cbindgen.toml"):
            self.write(path, "committed\n")
        environment = {
            "PATH": f"{self.tools}{os.pathsep}{os.environ['PATH']}",
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_CONFIG_NOSYSTEM": "1",
        }
        patch = mock.patch.dict(os.environ, environment)
        patch.start()
        self.addCleanup(patch.stop)
        self.git("init", "--quiet")
        self.commit()

    def write(self, path: Path, text: str) -> None:
        """Write a file of the repository."""
        (self.root / path).parent.mkdir(parents=True, exist_ok=True)
        (self.root / path).write_text(text, encoding="utf-8")

    def git(self, *arguments: str) -> None:
        """Run git in the repository."""
        command = ["git", *arguments]
        subprocess.run(command, cwd=self.root, check=True)

    def commit(self) -> None:
        """Commit every file."""
        self.git("add", "--all")
        self.git("-c", "user.name=test", "-c", "user.email=test@example.com", "commit", "--quiet", "-m", "headers")

    def cargo_does(self, header: str = "committed\n", status: int = 0, copies: tuple[Path, ...] | None = None) -> None:
        """Set the header the stub writes, its exit status and the copies it replaces."""
        (self.tools / "next.h").write_text(header, encoding="utf-8")
        (self.tools / "status").write_text(str(status), encoding="utf-8")
        written = gate.HEADER_COPIES if copies is None else copies
        (self.tools / "copies").write_text("\n".join(map(str, written)), encoding="utf-8")

    def drift(self) -> tuple[int, str]:
        """Run the check and return the exit status and the output."""
        output = io.StringIO()
        with redirect_stdout(output):
            status = gate.check_drift(self.root)
        return status, output.getvalue()

    def test_equal_copies_pass_and_every_path_is_printed(self) -> None:
        """Equal copies pass and every path is printed."""
        status, output = self.drift()
        assert status == 0
        for path in gate.HEADER_COPIES:
            assert f"compared {path}: up to date" in output
        assert "2 copies compared, 0 differ" in output

    def test_a_regenerated_header_that_differs_fails(self) -> None:
        """A regenerated header that differs fails."""
        self.cargo_does("regenerated\n")
        status, output = self.drift()
        assert status == 1
        assert output.count("+regenerated") == 2
        assert "2 copies compared, 2 differ" in output

    def test_one_stale_committed_copy_fails(self) -> None:
        """One stale committed copy fails."""
        self.write(gate.HEADER_COPIES[1], "stale\n")
        self.commit()
        status, output = self.drift()
        assert status == 1
        assert f"compared {gate.HEADER_COPIES[0]}: up to date" in output
        assert f"compared {gate.HEADER_COPIES[1]}: differs from HEAD" in output

    def test_a_build_that_writes_no_header_is_an_error(self) -> None:
        """A build that writes no header is an error."""
        for copies in ((), gate.HEADER_COPIES[:1]):
            with self.subTest(copies=copies):
                self.cargo_does(copies=copies)
                assert "nothing to compare" in error_of(self.drift)

    def test_a_failed_build_is_an_error(self) -> None:
        """A failed build is an error."""
        self.cargo_does(status=1)
        assert "build failed" in error_of(self.drift)

    def test_an_extra_or_missing_tracked_copy_is_an_error(self) -> None:
        """An extra or missing tracked copy is an error."""
        self.write(Path("packages/java/natives/spikard.h"), "copy\n")
        self.commit()
        assert "packages/java/natives/spikard.h" in error_of(self.drift)
        self.git("rm", "--quiet", "-r", "packages")
        self.commit()
        assert "tracked copies" in error_of(self.drift)


CALLER_HEADER = """\
int32_t spikard_app_get(SpikardHandle owner, char *(*callback)(void *context, const char *request),
                        void *context, void (*context_free)(void *context), const char *path);
int32_t spikard_app_ep_run(SpikardHandle owner);
"""
JAVA_CALLER = """\
/** Calls spikard_app_get. */
MemorySegment address = LOOKUP.find("spikard_app_get").or(() -> LOOKUP.find("_spikard_app_get")).orElseThrow();
FunctionDescriptor get = FunctionDescriptor.of(
    ValueLayout.JAVA_INT, // the result, as ValueLayout.JAVA_INT
    ValueLayout.JAVA_LONG, ValueLayout.ADDRESS, ValueLayout.ADDRESS, ValueLayout.ADDRESS, ValueLayout.ADDRESS
);
MemorySegment run = LOOKUP.find("spikard_app_ep_run").orElseThrow();
FunctionDescriptor descriptor = FunctionDescriptor.of(ValueLayout.JAVA_INT, ValueLayout.JAVA_LONG);
"""
CSHARP_CALLER = """\
public static extern int spikard_app_get(
    ulong owner,
    HandlerCallback callback,
    IntPtr context,
    ContextFree contextFree,
    [MarshalAs(UnmanagedType.LPUTF8Str)] string path
);
"""


class CallerTests(unittest.TestCase):
    """Compare sample Java and C# declarations with a header."""

    def check(
        self, header: str = CALLER_HEADER, java: str = JAVA_CALLER, csharp: str = CSHARP_CALLER
    ) -> tuple[int, str]:
        """Run the check and return the exit status and the output."""
        sources = {
            gate.HEADER: header,
            Path("packages/java/src/main/java/App.java"): java,
            Path("packages/csharp/src/Spikard/Native.cs"): csharp,
        }
        with tempfile.TemporaryDirectory() as directory:
            for path, text in sources.items():
                (Path(directory) / path).parent.mkdir(parents=True)
                (Path(directory) / path).write_text(text, encoding="utf-8")
            output = io.StringIO()
            with redirect_stdout(output):
                status = gate.check_callers(Path(directory))
        return status, output.getvalue()

    def test_declarations_with_every_parameter_pass(self) -> None:
        """Declarations with every parameter pass."""
        assert self.check() == (0, "2 declarations examined, 0 problems\n")

    def test_a_java_descriptor_can_have_a_name(self) -> None:
        """A Java descriptor can have a name."""
        java = """\
            private static final FunctionDescriptor HANDLER = FunctionDescriptor.of(ADDRESS, ADDRESS, ADDRESS);
            private static final FunctionDescriptor REGISTRATION =
                    FunctionDescriptor.of(JAVA_INT, JAVA_LONG, ADDRESS, ADDRESS, ADDRESS, ADDRESS);
            static final MethodHandle GET = link("spikard_app_get", REGISTRATION);
        """
        assert self.check(java=java) == (0, "2 declarations examined, 0 problems\n")
        status, output = self.check(java=java.replace("REGISTRATION)", "HANDLER)"))
        assert status == 1
        assert "App.java: spikard_app_get has 2 parameters, not 5" in output

    def test_a_declaration_without_the_destructor_fails(self) -> None:
        """A declaration without the destructor fails."""
        status, output = self.check(
            java=JAVA_CALLER.replace("ValueLayout.JAVA_LONG, ValueLayout.ADDRESS, ", "ValueLayout.JAVA_LONG, ", 1)
        )
        assert status == 1
        assert "App.java: spikard_app_get has 4 parameters, not 5" in output
        status, output = self.check(csharp=CSHARP_CALLER.replace("    ContextFree contextFree,\n", ""))
        assert status == 1
        assert "Native.cs: spikard_app_get has 4 parameters, not 5" in output

    def test_nothing_to_compare_is_an_error(self) -> None:
        """Nothing to compare is an error."""
        assert "no function takes" in error_of(
            partial(self.check, header=CALLER_HEADER.replace("context_free", "other"))
        )
        assert "no .java file" in error_of(partial(self.check, java="class App {}"))
        assert "no .cs file" in error_of(partial(self.check, csharp="class App {}"))


class AbiTests(unittest.TestCase):
    """Run a program against a library with another ABI version; the C compiler is a stub."""

    def setUp(self) -> None:
        """Create the stub and the header."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        compiler = write_tool(self.root, "cc", FAKE_COMPILER)
        (self.root / "program").write_text("library", encoding="utf-8")
        (self.root / "status").write_text("0", encoding="utf-8")
        (self.root / gate.HEADER).parent.mkdir(parents=True)
        self.header("#define SPIKARD_ABI_VERSION 7\nuint32_t spikard_abi_version(void);\nvoid spikard_app_new(void);\n")
        patch = mock.patch.dict(os.environ, {"CC": str(compiler)})
        patch.start()
        self.addCleanup(patch.stop)

    def header(self, text: str) -> None:
        """Write the header."""
        (self.root / gate.HEADER).write_text(text, encoding="utf-8")

    def abi(self, program: str) -> int:
        """Run the check with a Python program."""
        with redirect_stdout(io.StringIO()):
            return gate.check_abi(self.root, [sys.executable, "-c", program])

    def test_a_program_that_names_both_versions_and_fails_passes(self) -> None:
        """A program that names both versions and fails passes."""
        rejection = "The library has ABI version 8, but this binding\\nneeds ABI version 7; reinstall"
        assert self.abi(f"raise SystemExit('{rejection}')") == 0
        assert self.abi(f"print('{rejection}')") == 1
        assert self.abi("raise SystemExit('segmentation fault')") == 1
        assert self.abi(f"raise SystemExit('{rejection}; {gate.OTHER_ABI_CALL}spikard_app_new')") == 1

    @unittest.skipUnless(shutil.which("cc"), "no C compiler")
    def test_a_call_of_the_built_library_is_named(self) -> None:
        """A call of the built library is named, and its version can be read."""
        header = (self.root / gate.HEADER).read_text(encoding="utf-8")
        with mock.patch.dict(os.environ, {"CC": str(shutil.which("cc"))}):
            library = gate.write_other_library(self.root, header, 8)
        load = f"import ctypes; library = ctypes.CDLL({str(library)!r}); "
        version = subprocess.run(
            [sys.executable, "-c", f"{load}raise SystemExit(library.spikard_abi_version())"], check=False
        )
        assert version.returncode == 8
        call = subprocess.run(
            [sys.executable, "-c", f"{load}library.spikard_app_new()"], stderr=subprocess.PIPE, check=False
        )
        assert call.returncode != 0
        assert f"{gate.OTHER_ABI_CALL}spikard_app_new".encode() in call.stderr

    def test_the_program_gets_the_library(self) -> None:
        """The program gets the library."""
        program = (
            "import os, sys; sys.exit(open(os.environ['SPIKARD_FFI_LIB_PATH']).read() + str(os.listdir(sys.argv[1])))"
        )
        output = io.StringIO()
        with redirect_stdout(output):
            gate.check_abi(self.root, [sys.executable, "-c", program, "{library_dir}"])
        assert "library['" in output.getvalue()

    def test_the_library_has_every_name_of_the_header(self) -> None:
        """The library has every name of the header."""
        header = (self.root / gate.HEADER).read_text(encoding="utf-8")
        gate.write_other_library(self.root, header, 8)
        source = (self.root / "other.c").read_text(encoding="utf-8")
        assert "uint32_t spikard_abi_version(void) { return 8; }" in source
        assert 'void spikard_app_new(void) { refuse("spikard_app_new"); }' in source
        assert source.count("spikard_abi_version") == 1

    def test_a_check_without_a_version_or_a_program_is_an_error(self) -> None:
        """A check without a version or a program is an error."""
        assert "no program" in error_of(partial(gate.check_abi, self.root, []))
        self.header("void spikard_app_new(void);\n")
        assert "no SPIKARD_ABI_VERSION" in error_of(partial(self.abi, "pass"))


class SmokeTests(unittest.TestCase):
    """Run the smoke test with a stub for the C compiler."""

    def setUp(self) -> None:
        """Create the stubs."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)
        self.compiler = write_tool(self.directory, "cc", FAKE_COMPILER)

    def smoke(self, program: str = "", status: int = 0) -> int:
        """Run the check on a shell script in place of the compiled program."""
        (self.directory / "program").write_text(f"#!/bin/sh\n{program}\n", encoding="utf-8")
        (self.directory / "status").write_text(str(status), encoding="utf-8")
        with mock.patch.dict(os.environ, {"CC": str(self.compiler)}), redirect_stdout(io.StringIO()):
            return gate.run_smoke(ROOT, self.directory, ROOT / gate.HEADER.parent)

    def test_the_result_of_the_program_is_the_result_of_the_check(self) -> None:
        """The result of the program is the result of the check."""
        (self.directory / "libspikard_ffi.so").touch()
        assert self.smoke("echo '3 checks, 0 failures'") == 0
        assert self.smoke("echo '3 checks, 1 failures'; exit 1") == 1

    def test_the_command_line_runs_the_check(self) -> None:
        """The CI command reaches the check."""
        (self.directory / "libspikard_ffi.so").touch()
        (self.directory / "program").write_text("#!/bin/sh\necho '3 checks, 0 failures'\n", encoding="utf-8")
        (self.directory / "status").write_text("0", encoding="utf-8")
        with mock.patch.dict(os.environ, {"CC": str(self.compiler)}), redirect_stdout(io.StringIO()):
            assert gate.main(["smoke", "--library-dir", str(self.directory)]) == 0

    def test_a_program_that_does_not_compile_fails(self) -> None:
        """A program that does not compile fails."""
        (self.directory / "libspikard_ffi.dylib").touch()
        assert self.smoke("echo '3 checks, 0 failures'", status=1) == 1

    def test_a_program_that_checks_nothing_is_an_error(self) -> None:
        """A program that checks nothing is an error."""
        (self.directory / "libspikard_ffi.so").touch()
        for program in ("exit 0", "echo '0 checks, 0 failures'"):
            with self.subTest(program=program):
                assert "no checks" in error_of(partial(self.smoke, program))

    def test_the_result_is_kept_for_the_support_matrix(self) -> None:
        """With E2E_REPORTS the run leaves a status and the output, also when it is an error."""
        (self.directory / "libspikard_ffi.so").touch()
        kept = self.directory / "reports"
        (self.directory / "status").write_text("0", encoding="utf-8")
        cases = (
            ("echo '3 checks, 0 failures'", 0, False),
            ("echo '3 checks, 1 failures'; exit 1", 1, False),
            ("exit 0", 1, True),
        )
        for program, status, is_error in cases:
            with self.subTest(program=program):
                (self.directory / "program").write_text(f"#!/bin/sh\n{program}\n", encoding="utf-8")
                environment = {"CC": str(self.compiler), "E2E_REPORTS": str(kept)}
                with mock.patch.dict(os.environ, environment), redirect_stdout(io.StringIO()) as printed:
                    check = partial(gate.smoke, ROOT, self.directory, ROOT / gate.HEADER.parent)
                    assert bool(error_of(check)) == is_error
                result = json.loads((kept / "ffi/run.json").read_text(encoding="utf-8"))
                assert result["status"] == status
                assert bool(result["problems"]) == is_error
                assert (kept / "ffi/output.log").read_text(encoding="utf-8") == printed.getvalue()

    def test_a_missing_library_is_an_error(self) -> None:
        """A missing library is an error."""
        assert "no shared library" in error_of(self.smoke)


if __name__ == "__main__":
    unittest.main()
