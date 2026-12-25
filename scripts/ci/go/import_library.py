"""Add the MinGW import library of the DLL to a Go native archive for Windows.

usage: import_library.py ARCHIVE

The archive holds spikard_ffi.dll and spikard_ffi.lib, a static library for the MSVC linker. cgo links with MinGW, and
for `-lspikard_ffi` its linker takes spikard_ffi.lib before spikard_ffi.dll. That fails, because MinGW lacks the MSVC
runtime. The linker looks for libspikard_ffi.dll.a before both. The binding cannot name the DLL instead: Go refuses
`-l:spikard_ffi.dll` in a #cgo line.

The script reads the exported names from the DLL and runs dlltool, which is part of MinGW. Run it before the checksum
of the archive is written. Exits 1 when a step fails.
"""

from __future__ import annotations

import io
import os
import struct
import sys
import tarfile
import tempfile
from pathlib import Path, PurePosixPath

from native_setup import SetupError, step

# The machine of a PE file and its name in dlltool. ~keep
MACHINES = {0x8664: "i386:x86-64", 0xAA64: "arm64"}
PE32_PLUS = 0x20B
OPTIONAL_HEADER = 24
EXPORT_DIRECTORY = 112
SECTION_SIZE = 40


def u16(data: bytes, offset: int) -> int:
    """Read a 16-bit number."""
    return struct.unpack_from("<H", data, offset)[0]


def u32(data: bytes, offset: int) -> int:
    """Read a 32-bit number."""
    return struct.unpack_from("<I", data, offset)[0]


def read_exports(dll: bytes) -> tuple[str, list[str]]:
    """Return the dlltool name of the machine and the exported names of a 64-bit DLL."""
    header = u32(dll, 0x3C) if dll[:2] == b"MZ" else 0
    optional = header + OPTIONAL_HEADER
    if not header or dll[header : header + 4] != b"PE\0\0" or u16(dll, optional) != PE32_PLUS:
        raise SetupError("the archive holds a .dll that is not a 64-bit DLL")
    machine = MACHINES.get(u16(dll, header + 4))
    if machine is None:
        raise SetupError(f"the DLL is for the unknown machine {u16(dll, header + 4):#x}")
    table = optional + u16(dll, header + 20)
    sections = [table + number * SECTION_SIZE for number in range(u16(dll, header + 6))]

    def offset(address: int) -> int:
        """The place in the file of an address in memory."""
        for section in sections:
            size, start, raw_size, raw = struct.unpack_from("<4I", dll, section + 8)
            if start <= address < start + max(size, raw_size):
                return address - start + raw
        raise SetupError(f"no section of the DLL holds the address {address:#x}")

    directory = u32(dll, optional + EXPORT_DIRECTORY)
    if not directory:
        raise SetupError("the DLL exports nothing")
    exports = offset(directory)
    count = u32(dll, exports + 24)
    if not count:
        raise SetupError("the DLL exports no name")
    names = offset(u32(dll, exports + 32))
    starts = [offset(u32(dll, names + 4 * number)) for number in range(count)]
    return machine, [dll[start : dll.index(b"\0", start)].decode("ascii") for start in starts]


def import_library(name: str, dll: bytes) -> bytes:
    """Create the import library of a DLL with dlltool."""
    machine, exports = read_exports(dll)
    print(f"{name} exports {len(exports)} names for {machine}")
    with tempfile.TemporaryDirectory(prefix="spikard-go-import-") as scratch:
        directory = Path(scratch)
        definition = "".join(f"  {export}\n" for export in exports)
        (directory / "exports.def").write_text(f'LIBRARY "{name}"\nEXPORTS\n{definition}', encoding="ascii")
        command = ["dlltool", "-m", machine, "-D", name, "-d", "exports.def", "-l", "import.a"]
        step(command, directory, dict(os.environ))
        library = directory / "import.a"
        if not library.is_file() or not library.stat().st_size:
            raise SetupError("dlltool wrote no import library")
        return library.read_bytes()


def add_import_library(archive: Path) -> str:
    """Write the archive again with the import library next to the DLL. Returns the name of the new member."""
    with tarfile.open(archive, "r:gz") as source:
        members = [(member, source.extractfile(member)) for member in source.getmembers()]
        content = [(member, file.read() if file else None) for member, file in members]
    found = [(member, data) for member, data in content if data is not None and member.name.endswith(".dll")]
    if len(found) != 1:
        raise SetupError(f"{archive} must hold one .dll file, found {[member.name for member, _ in found]}")
    member, dll = found[0]
    path = PurePosixPath(member.name)
    added = tarfile.TarInfo(str(path.with_name(f"lib{path.name}.a")))
    if any(other.name == added.name for other, _ in content):
        raise SetupError(f"{archive} already holds {added.name}")
    library = import_library(path.name, dll)
    added.size, added.mode, added.mtime = len(library), 0o644, member.mtime
    rewritten = archive.with_name(f"{archive.name}.new")
    with tarfile.open(rewritten, "w:gz") as target:
        for entry, data in [*content, (added, library)]:
            target.addfile(entry, None if data is None else io.BytesIO(data))
    rewritten.replace(archive)
    return added.name


def main(argv: list[str]) -> int:
    """Add the import library to one archive."""
    if len(argv) != 1:
        print("usage: import_library.py ARCHIVE", file=sys.stderr)
        return 2
    try:
        print(f"added {add_import_library(Path(argv[0]).resolve())} to {argv[0]}")
    except (SetupError, OSError, ValueError, tarfile.TarError, struct.error) as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
