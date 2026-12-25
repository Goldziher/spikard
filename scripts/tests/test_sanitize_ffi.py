"""Tests for the sanitizer runner: it must notice a run that examined nothing."""

from __future__ import annotations

import io
import re
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from typing import TYPE_CHECKING
from unittest import mock

if TYPE_CHECKING:
    from collections.abc import Callable

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/ci/python"))

import sanitize_ffi  # noqa: E402
from sanitize_ffi import CheckError  # noqa: E402

LIBRARIES = ("libspikard_jni.so", "libspikard_jni_handles.so")
MALLOC = "    #0 0x7f01 in malloc asan_malloc_linux.cpp:69 (libasan.so.8+0xfd9c7) (BuildId: e8ff)\n"
OWN = "    #1 0x7f02 in alloc::alloc::alloc /rustc/alloc.rs:95 (libspikard_jni.so+0x11ee) (BuildId: a94f)\n"
JVM = "    #1 0x7f03 in os::malloc(unsigned long) (/usr/lib/jvm/lib/server/libjvm.so+0xd0) (libjvm.so+0xd0)\n"
BELOW_JVM = "    #2 0x7f04 in new_string env.rs:10 (libspikard_jni.so+0x22ee) (BuildId: a94f)\n"
JVM_LEAK = f"Direct leak of 12 byte(s) in 1 object(s) allocated from:\n{MALLOC}{JVM}{BELOW_JVM}\n"
OWN_LEAK = f"Indirect leak of 64 byte(s) in 2 object(s) allocated from:\n{MALLOC}{OWN}\n"


def error_of(function: Callable[..., object], *arguments: object) -> str | None:
    """The message of the CheckError a call raises, or None when it passes."""
    try:
        function(*arguments)
    except CheckError as error:
        return str(error)
    return None


class SanitizeFfiTests(unittest.TestCase):
    """Check the parsing and the guards without building anything."""

    def setUp(self) -> None:
        """Keep the tests out of the summary of a CI job."""
        patcher = mock.patch.dict("os.environ")
        patcher.start()
        self.addCleanup(patcher.stop)
        sanitize_ffi.os.environ.pop("GITHUB_STEP_SUMMARY", None)

    def test_should_count_only_leaks_the_library_allocated(self) -> None:
        """A leak the JVM allocated for the library is not the library's."""
        assert sanitize_ffi.own_leaks(JVM_LEAK, LIBRARIES) == []
        assert sanitize_ffi.own_leaks(JVM_LEAK + OWN_LEAK, LIBRARIES) == [MALLOC + OWN]

    def test_should_read_a_leak_at_the_end_of_the_report(self) -> None:
        """The last stack line may lack a newline."""
        assert len(sanitize_ffi.own_leaks(OWN_LEAK.rstrip("\n"), LIBRARIES)) == 1

    def test_should_require_a_positive_number_of_checks(self) -> None:
        """No output, no checks and a failed check are all errors."""
        assert sanitize_ffi.checks_run("noise\nchecks: 12, failures: 0\n") == 12
        for output in ("", "checks: 0, failures: 0\n", "checks: 12, failures: 1\n"):
            with self.subTest(output=output):
                assert error_of(sanitize_ffi.checks_run, output)

    def test_should_require_the_smoke_test_to_run_checks(self) -> None:
        """A smoke test that exits 0 fails the command unless it reports a positive number of checks."""
        for output, expected in (
            ("noise\n12 checks, 0 failures\n", None),
            ("0 checks, 0 failures\n", "positive number of checks"),
            ("12 checks, 1 failures\n", "positive number of checks"),
            ("", "positive number of checks"),
        ):
            outputs = {"ownership": "checks: 3, failures: 0\n", "smoke": output}
            with (
                self.subTest(output=output),
                mock.patch.multiple(
                    sanitize_ffi,
                    build_library=mock.Mock(return_value={"spikard_ffi": [Path("libspikard_ffi.so")]}),
                    require_symbol=mock.Mock(),
                    compile_c=lambda source, _library: Path(source.stem),
                    run_planted=mock.Mock(),
                    run_clean=lambda program, outputs=outputs: outputs[program.name],
                ),
                redirect_stdout(io.StringIO()) as printed,
            ):
                error = error_of(sanitize_ffi.check_c_abi)
                if expected is None:
                    assert error is None
                    assert "12 C smoke test checks passed" in printed.getvalue()
                else:
                    assert expected in str(error)
                    assert "smoke" not in printed.getvalue()

    def test_should_require_every_miri_test_to_run(self) -> None:
        """Too few, too many, failed and missing tests are errors."""
        result = "test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.00s\n"
        assert sanitize_ffi.miri_tests_passed(result, 3) == 3
        for output, expected in (
            (result, 4),
            (result, 2),
            ("", 3),
            ("", 0),
            (result.replace("3 passed; 0", "2 passed; 1"), 3),
        ):
            with self.subTest(output=output, expected=expected):
                assert error_of(sanitize_ffi.miri_tests_passed, output, expected)

    def test_should_reject_an_ignored_miri_test(self) -> None:
        """An ignored test did not run."""
        result = "test result: ok. 3 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out\n"
        assert "1 ignored" in str(error_of(sanitize_ffi.miri_tests_passed, result, 3))

    def test_should_find_tests_in_the_miri_source(self) -> None:
        """The expected count comes from the source, so the pattern must match it."""
        source = sanitize_ffi.MIRI_TEST.read_text(encoding="utf-8")
        assert len(sanitize_ffi.RUST_TEST.findall(source)) == source.count("#[test]") > 0

    def test_should_list_built_files_and_skip_build_scripts(self) -> None:
        """A missing file is an error, not an empty result."""
        messages = (
            '{"reason":"compiler-artifact","target":{"name":"spikard-ffi","kind":["custom-build"]},'
            '"filenames":["/t/build-script-build"]}\n'
            '{"reason":"compiler-artifact","target":{"name":"spikard_ffi","kind":["cdylib","rlib"]},'
            '"filenames":["/t/libspikard_ffi.so","/t/libspikard_ffi.rlib"]}\n'
            '{"reason":"build-finished","success":true}\n'
        )
        files = sanitize_ffi.built_files(messages)
        assert sanitize_ffi.file_of(files, "spikard_ffi", ".so") == Path("/t/libspikard_ffi.so")
        for target, suffix in (("spikard_ffi", ".a"), ("other", ".so")):
            with self.subTest(target=target):
                assert error_of(sanitize_ffi.file_of, files, target, suffix)

    def test_should_fail_when_a_planted_defect_is_not_reported(self) -> None:
        """The exit code and the report both have to match."""
        program = Path("ownership")
        with mock.patch.object(sanitize_ffi, "run", return_value=(99, "detected memory leaks in f")):
            sanitize_ffi.run_planted(program, "leak", "memory leaks", "in f")
        for result in ((0, "detected memory leaks in f"), (99, "detected memory leaks")):
            with self.subTest(result=result), mock.patch.object(sanitize_ffi, "run", return_value=result):
                assert error_of(sanitize_ffi.run_planted, program, "leak", "memory leaks", "in f")

    def test_should_fail_on_a_report_even_when_the_program_exits_zero(self) -> None:
        """A report counts whatever the exit code, and so does the exit code."""
        for result in ((0, "==1==ERROR: LeakSanitizer: detected memory leaks"), (1, "")):
            with self.subTest(result=result), mock.patch.object(sanitize_ffi, "run", return_value=result):
                assert error_of(sanitize_ffi.run_clean, Path("smoke"))

    def test_should_fail_when_the_address_report_is_only_in_the_jvm_log(self) -> None:
        """The JVM run exits 0 after an AddressSanitizer report."""
        with tempfile.TemporaryDirectory() as directory:

            def write_report(*_arguments: object, **_options: object) -> tuple[int, str]:
                Path(directory, "jvm-asan.7").write_text(
                    "==7==ERROR: AddressSanitizer: heap-use-after-free", encoding="utf-8"
                )
                return 0, "checks: 1, failures: 0\n"

            with (
                mock.patch.object(sanitize_ffi, "TARGET_DIR", Path(directory)),
                mock.patch.object(sanitize_ffi, "run", side_effect=write_report),
            ):
                error = error_of(sanitize_ffi.run_jvm, Path("classes"), (Path("a.so"), Path("b.so")), Path("libasan"))
        assert "heap-use-after-free" in str(error)

    def test_should_fail_when_a_c_program_is_missing(self) -> None:
        """A moved smoke test must not be skipped."""
        source = ROOT / "crates/spikard-ffi/tests/absent.c"
        assert "does not exist" in str(error_of(sanitize_ffi.compile_c, source, Path("libspikard_ffi.so")))

    def test_should_exit_one_when_a_check_fails(self) -> None:
        """The failure reaches the exit code and the output."""
        failing = mock.Mock(side_effect=CheckError("nothing ran"))
        with (
            tempfile.TemporaryDirectory() as directory,
            mock.patch.object(sanitize_ffi, "TARGET_DIR", Path(directory)),
            mock.patch.dict(sanitize_ffi.COMMANDS, {"miri": failing}),
            mock.patch.object(sys, "argv", ["sanitize_ffi.py", "miri"]),
            mock.patch.object(sys, "platform", "linux"),
            redirect_stdout(io.StringIO()) as output,
        ):
            assert sanitize_ffi.main() == 1
        assert "nothing ran" in output.getvalue()

    def test_should_declare_every_jni_method_that_takes_a_handle(self) -> None:
        """The Java test calls the declared methods, so an export it lacks would not be tested."""
        source = (ROOT / "crates/spikard-jni/src/lib.rs").read_text(encoding="utf-8")
        exports = re.findall(r"fn Java_dev_spikard_SpikardBridge_(\w+)\(([^)]*)\)", source)
        expected = {
            (name, "request_json: JString" in parameters)
            for name, parameters in exports
            if "handle: jlong" in parameters
        }
        bridge = (sanitize_ffi.JNI_TESTS / "dev/spikard/SpikardBridge.java").read_text(encoding="utf-8")
        declared = re.findall(r"static native \w+ (\w+)\(long handle(, String requestJson)?\);", bridge)
        assert expected
        assert {(name, bool(request)) for name, request in declared} == expected


if __name__ == "__main__":
    unittest.main()
