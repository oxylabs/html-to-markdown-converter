"""Checks built wheels, and tests them the way users install them.

    python check_wheels.py inspect DIST
        For every wheel in DIST: its size, and whether its native module keeps to the platform
        tag: no glibc symbol newer than the manylinux baseline (none at all on musllinux), a
        minimum macOS version no newer than the tag's, and only system, C runtime and Python
        DLLs on Windows. On Linux, also that the module holds nothing of GCC's runtime (its
        start-up code, libgcc) nor of glibc, is linked by zig, and that the wheel bundles no
        library.

    python check_wheels.py native FILE...
        The same Linux checks for other native modules, such as the Node.js addons.

    python check_wheels.py test DIST PYTHON...
        For every interpreter: a new virtual environment, the pinned test tools, the wheel that
        pip picks from DIST, and the package's tests (run from the package directory).

Only the standard library is used, so any Python on the build machine can run it.
"""

from __future__ import annotations

import os
import re
import struct
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

PACKAGE = "html-to-markdown-converter"
PROJECT = Path(__file__).resolve().parents[1]
REQUIREMENTS = PROJECT / "requirements-test.txt"

# DLLs a Windows module may import: the system, the C runtime and Python (python3.dll and
# python3t.dll for the stable ABIs, python314.dll and python314t.dll for one version).
WINDOWS_DLLS = re.compile(
    r"(kernel32|ntdll|advapi32|bcrypt|bcryptprimitives|crypt32|ncrypt|secur32|userenv|ws2_32"
    r"|shell32|ole32|oleaut32|vcruntime140(_1)?|api-ms-win-[a-z0-9-]+|python3(\d+)?t?)\.dll",
    re.IGNORECASE,
)


def main(argv: list[str]) -> int:
    """Run ``inspect <dist>``, ``native <file>...`` or ``test <dist> <python>...``.

    Returns the exit status.
    """
    if len(argv) >= 2 and argv[0] == "inspect":
        return inspect(Path(argv[1]))
    if len(argv) >= 2 and argv[0] == "native":
        return native([Path(name) for name in argv[1:]])
    if len(argv) >= 3 and argv[0] == "test":
        return test(Path(argv[1]).resolve(), argv[2:])
    print(__doc__, file=sys.stderr)
    return 2


def inspect(dist: Path) -> int:
    """Check every wheel in ``dist`` against its platform tag; return the exit status."""
    wheels = sorted(dist.glob("*.whl"))
    if not wheels:
        print(f"no wheels in {dist}", file=sys.stderr)
        return 1
    failures = 0
    rows = []
    for wheel in wheels:
        platform = wheel.stem.split("-")[-1]
        with zipfile.ZipFile(wheel) as archive:
            names = archive.namelist()
            modules = [n for n in names if n.endswith((".so", ".pyd"))]
            bundled = [n for n in names if ".libs/" in n or ".so." in n.rsplit("/", 1)[-1]]
            problem: str | None
            if bundled:
                problem = f"bundles libraries {bundled}"
            elif len(modules) != 1:
                problem = f"expected one native module, found {modules}"
            else:
                try:
                    problem = check_module(platform, archive.read(modules[0]))
                except ValueError as error:
                    problem = f"unreadable module: {error}"
        size = wheel.stat().st_size
        rows.append((wheel.name, size, problem))
        print(f"{wheel.name}: {size / 1024:.0f} KiB, {problem or 'ok'}")
        failures += problem is not None
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a", encoding="utf-8") as out:
            out.write("| Wheel | Size | Check |\n|---|---:|---|\n")
            for name, size, problem in rows:
                out.write(f"| `{name}` | {size / 1024:.0f} KiB | {problem or 'ok'} |\n")
    return 1 if failures else 0


def check_module(platform: str, data: bytes) -> str | None:
    """Return what is wrong when the module does not keep to the platform tag, else None."""
    if "manylinux" in platform:
        limit = manylinux_glibc(platform)
        newest = max(glibc_versions(data), default=None)
        if newest is not None and newest > limit:
            return f"needs glibc {fmt(newest)}, more than the tag's {fmt(limit)}"
        return toolchain_problem(data)
    if "musllinux" in platform:
        needed = glibc_versions(data)
        if needed:
            return f"needs glibc {fmt(max(needed))} on musl"
        return toolchain_problem(data)
    if platform.startswith("macosx_"):
        match = re.match(r"macosx_(\d+)_(\d+)_", platform)
        if not match:
            return f"unreadable macOS tag {platform}"
        tag = (int(match[1]), int(match[2]))
        minimum = macos_minimum(data)
        if minimum is None:
            return "no minimum macOS version in the module"
        if minimum[:2] > tag:
            return f"needs macOS {fmt(minimum)}, more than the tag's {fmt(tag)}"
        return None
    if platform.startswith("win"):
        unexpected = [dll for dll in windows_imports(data) if not WINDOWS_DLLS.fullmatch(dll)]
        return f"unexpected DLLs {unexpected}" if unexpected else None
    return f"unknown platform tag {platform}"


def manylinux_glibc(platform: str) -> tuple[int, ...]:
    """Return the newest glibc version a manylinux platform tag allows."""
    if "manylinux2014" in platform:
        return (2, 17)
    match = re.search(r"manylinux_(\d+)_(\d+)", platform)
    if not match:
        raise ValueError(f"unreadable manylinux tag {platform}")
    return (int(match[1]), int(match[2]))


def glibc_versions(elf: bytes) -> list[tuple[int, ...]]:
    """Return the glibc symbol versions an ELF module needs (its GNU version-needs section)."""
    if elf[:4] != b"\x7fELF":
        raise ValueError("not an ELF file")
    wide = elf[4] == 2
    order = "<" if elf[5] == 1 else ">"
    if wide:
        (shoff,) = struct.unpack_from(order + "Q", elf, 0x28)
        shentsize, shnum = struct.unpack_from(order + "HH", elf, 0x3A)
    else:
        (shoff,) = struct.unpack_from(order + "I", elf, 0x20)
        shentsize, shnum = struct.unpack_from(order + "HH", elf, 0x2E)
    sections = []
    for index in range(shnum):
        at = shoff + index * shentsize
        if wide:
            _, kind, _, _, offset, _, link, info = struct.unpack_from(order + "IIQQQQII", elf, at)
        else:
            _, kind, _, _, offset, _, link, info = struct.unpack_from(order + "IIIIIIII", elf, at)
        sections.append((kind, offset, link, info))
    versions = set()
    for kind, offset, link, count in sections:
        if kind != 0x6FFFFFFE:  # SHT_GNU_verneed
            continue
        strings = sections[link][1]
        entry = offset
        for _ in range(count):
            _, aux_count, _, aux, following = struct.unpack_from(order + "HHIII", elf, entry)
            at = entry + aux
            for _ in range(aux_count):
                _, _, _, name, step = struct.unpack_from(order + "IHHII", elf, at)
                text = elf[strings + name : elf.index(b"\0", strings + name)].decode("ascii")
                match = re.fullmatch(r"GLIBC_(\d+(?:\.\d+)*)", text)
                if match:
                    versions.add(tuple(int(part) for part in match[1].split(".")))
                at += step
            entry += following
    return sorted(versions)


def native(files: list[Path]) -> int:
    """Run the Linux toolchain checks on native modules; return the exit status."""
    failures = 0
    for file in files:
        problem = toolchain_problem(file.read_bytes())
        print(f"{file.name}: {problem or 'ok'}")
        failures += problem is not None
    return 1 if failures else 0


def toolchain_problem(elf: bytes) -> str | None:
    """Return what of the GCC toolchain's runtime an ELF module contains or needs, else None.

    Checked on what stripping keeps: GCC's start-up code leaves a `.tm_clone_table` section, and
    its runtime library would be a needed `libgcc_s`. The module must be linked by zig's linker,
    which never adds GCC's runtime. Objects that GCC compiled from other projects' code (such
    as LLVM's compiler-rt in Rust's prebuilt standard library for Arm64 musl) are printed.
    glibc's small `stat` helpers (LGPL), which a build for glibc older than 2.33 links in, are
    refused: calls to `__xstat` show them.
    """
    sections = elf_sections(elf)
    if ".tm_clone_table" in sections:
        return "contains GCC's start-up code (.tm_clone_table)"
    needed = [name for name in needed_libraries(elf, sections) if name.startswith("libgcc")]
    if needed:
        return f"needs GCC's runtime {needed}"
    comment = sections.get(".comment", b"")
    if not re.search(rb"Linker: LLD [^\0]*zig", comment):
        return "not linked by zig's linker"
    compilers = sorted({m.decode() for m in re.findall(rb"GCC: \([^\0]*", comment)})
    if compilers:
        print(f"  note: objects compiled by {compilers}")
    stat_helpers = (b"__xstat", b"__fxstat", b"__lxstat")
    if any(name.startswith(stat_helpers) for name in dynamic_undefined(elf, sections)):
        return "contains glibc's stat helpers (built for glibc older than 2.33)"
    return None


def elf_sections(elf: bytes) -> dict[str, bytes]:
    """Return an ELF file's sections by name (empty for SHT_NOBITS ones)."""
    if elf[:4] != b"\x7fELF":
        raise ValueError("not an ELF file")
    wide = elf[4] == 2
    order = "<" if elf[5] == 1 else ">"
    if wide:
        (shoff,) = struct.unpack_from(order + "Q", elf, 0x28)
        shentsize, shnum, shstrndx = struct.unpack_from(order + "HHH", elf, 0x3A)
    else:
        (shoff,) = struct.unpack_from(order + "I", elf, 0x20)
        shentsize, shnum, shstrndx = struct.unpack_from(order + "HHH", elf, 0x2E)
    headers = []
    for index in range(shnum):
        at = shoff + index * shentsize
        if wide:
            name, kind, _, _, offset, size = struct.unpack_from(order + "IIQQQQ", elf, at)
        else:
            name, kind, _, _, offset, size = struct.unpack_from(order + "IIIIII", elf, at)
        headers.append((name, kind, offset, size))
    names_offset = headers[shstrndx][2]
    sections = {}
    for name, kind, offset, size in headers:
        start = names_offset + name
        label = elf[start : elf.index(b"\0", start)].decode("ascii", "replace")
        sections[label] = b"" if kind == 8 else elf[offset : offset + size]  # 8: SHT_NOBITS
    return sections


def needed_libraries(elf: bytes, sections: dict[str, bytes]) -> list[str]:
    """Return the libraries an ELF file needs (DT_NEEDED entries of `.dynamic`)."""
    wide = elf[4] == 2
    order = "<" if elf[5] == 1 else ">"
    entry = "qQ" if wide else "iI"
    step = struct.calcsize(order + entry)
    strings = sections.get(".dynstr", b"")
    names = []
    dynamic = sections.get(".dynamic", b"")
    for at in range(0, len(dynamic) - step + 1, step):
        tag, value = struct.unpack_from(order + entry, dynamic, at)
        if tag == 0:
            break
        if tag == 1:  # DT_NEEDED
            names.append(strings[value : strings.index(b"\0", value)].decode("ascii", "replace"))
    return names


def dynamic_undefined(elf: bytes, sections: dict[str, bytes]) -> list[bytes]:
    """Return the names of the undefined symbols in `.dynsym`."""
    wide = elf[4] == 2
    order = "<" if elf[5] == 1 else ">"
    layout = "IBBHQQ" if wide else "IIIBBH"
    step = struct.calcsize(order + layout)
    strings = sections.get(".dynstr", b"")
    symbols = sections.get(".dynsym", b"")
    names = []
    for at in range(step, len(symbols) - step + 1, step):
        fields = struct.unpack_from(order + layout, symbols, at)
        name, index = (fields[0], fields[3]) if wide else (fields[0], fields[5])
        if index == 0 and name:  # SHN_UNDEF
            names.append(strings[name : strings.index(b"\0", name)])
    return names


def macos_minimum(macho: bytes) -> tuple[int, int, int] | None:
    """Return the minimum macOS version from a 64-bit Mach-O module's load commands."""
    if macho[:4] != b"\xcf\xfa\xed\xfe":
        raise ValueError("not a 64-bit little-endian Mach-O file")
    (count,) = struct.unpack_from("<I", macho, 16)
    at = 32
    for _ in range(count):
        command, size = struct.unpack_from("<II", macho, at)
        if command == 0x32:  # LC_BUILD_VERSION
            (version,) = struct.unpack_from("<I", macho, at + 12)
        elif command == 0x24:  # LC_VERSION_MIN_MACOSX
            (version,) = struct.unpack_from("<I", macho, at + 8)
        else:
            at += size
            continue
        return (version >> 16, (version >> 8) & 0xFF, version & 0xFF)
    return None


def windows_imports(pe: bytes) -> list[str]:
    """Return the DLLs a PE module imports (its import directory)."""
    if pe[:2] != b"MZ":
        raise ValueError("not a PE file")
    (header,) = struct.unpack_from("<I", pe, 0x3C)
    if pe[header : header + 4] != b"PE\0\0":
        raise ValueError("no PE signature")
    sections_count, optional_size = struct.unpack_from("<H12xH", pe, header + 6)
    optional = header + 24
    (magic,) = struct.unpack_from("<H", pe, optional)
    directories = optional + (112 if magic == 0x20B else 96)
    (imports,) = struct.unpack_from("<I", pe, directories + 8)
    sections = []
    for index in range(sections_count):
        at = optional + optional_size + index * 40
        virtual_size, address, raw_size, raw = struct.unpack_from("<IIII", pe, at + 8)
        sections.append((address, max(virtual_size, raw_size), raw))

    def offset(rva: int) -> int:
        for address, size, raw in sections:
            if address <= rva < address + size:
                return int(rva - address + raw)
        raise ValueError(f"address {rva:#x} is in no section")

    names: list[str] = []
    at = offset(imports)
    while True:
        lookup, _, _, name, thunks = struct.unpack_from("<IIIII", pe, at)
        if not (lookup or name or thunks):
            return names
        start = offset(name)
        names.append(pe[start : pe.index(b"\0", start)].decode("ascii"))
        at += 20


def fmt(version: tuple[int, ...]) -> str:
    """Return a version as dotted numbers."""
    return ".".join(str(part) for part in version)


# Prints which interpreter runs and which wheel pip installed for it.
DESCRIBE = """
import importlib.metadata, sys, sysconfig
wheel = importlib.metadata.distribution(sys.argv[1]).read_text("WHEEL")
tags = [line.split(": ", 1)[1] for line in wheel.splitlines() if line.startswith("Tag: ")]
build = "free-threaded" if sysconfig.get_config_var("Py_GIL_DISABLED") else "with the GIL"
print("Python " + sys.version.split()[0] + " (" + build + "): wheel " + ", ".join(tags))
"""


def test(dist: Path, pythons: list[str]) -> int:
    """Install the wheel into each Python and run the tests there; return the exit status."""
    for python in pythons:
        venv = Path(tempfile.mkdtemp(prefix="wheel-test-")) / "venv"
        run([python, "-m", "venv", str(venv)])
        bin_dir = venv / ("Scripts" if os.name == "nt" else "bin")
        interpreter = str(bin_dir / ("python.exe" if os.name == "nt" else "python"))
        pip = [interpreter, "-m", "pip", "install", "-q", "--disable-pip-version-check"]
        run(pip + ["--require-hashes", "-r", str(REQUIREMENTS)])
        local = ["--no-index", "--no-deps", "--only-binary", ":all:", "--find-links", str(dist)]
        run([*pip, *local, PACKAGE])
        run([interpreter, "-c", DESCRIBE, PACKAGE])
        # Run from the package directory, whose sources are not importable from there, so the
        # tests use the installed package; the environment's scripts (`htm`) come first.
        env = dict(
            os.environ,
            PATH=str(bin_dir) + os.pathsep + os.environ.get("PATH", ""),
            PYTHONDONTWRITEBYTECODE="1",
        )
        pytest = [interpreter, "-m", "pytest", "-q", "-p", "no:cacheprovider", "tests"]
        run(pytest, cwd=PROJECT, env=env)
    return 0


def run(command: list[str], cwd: Path | None = None, env: dict[str, str] | None = None) -> None:
    """Run a command, failing on a non-zero exit status."""
    subprocess.run(command, check=True, cwd=cwd, env=env)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
