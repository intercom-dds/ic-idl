# Copyright 2026 KONGSBERG
#
# Redistribution and use in source and binary forms, with or without
# modification, are permitted provided that the following conditions are met:
#
# 1. Redistributions of source code must retain the above copyright notice,
#    this list of conditions and the following disclaimer.
#
# 2. Redistributions in binary form must reproduce the above copyright notice,
#    this list of conditions and the following disclaimer in the documentation
#    and/or other materials provided with the distribution.
#
# 3. Neither the name of the copyright holder nor the names of its contributors
#    may be used to endorse or promote products derived from this software
#    without specific prior written permission.
#
# THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
# ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
# WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
# DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
# FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
# DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
# SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
# CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
# OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
# OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

import platform
import shutil
import subprocess
from pathlib import Path
from typing import NamedTuple

import pytest

from conftest import make_output_dir, run_codegen, list_generated_files


class CxxCompiler(NamedTuple):
    path: str
    kind: str


def detect_cxx_compiler(requested: str | None) -> CxxCompiler | None:
    """Detect available C++ compiler, preferring the requested one if specified."""
    if requested:
        path = shutil.which(requested)
        if path:
            kind = _detect_compiler_kind(requested)
            return CxxCompiler(path, kind)
        return None

    if platform.system() == "Windows":
        candidates = ["cl.exe", "clang++.exe"]
    else:
        candidates = ["g++", "clang++"]

    for candidate in candidates:
        path = shutil.which(candidate)
        if path:
            kind = _detect_compiler_kind(candidate)
            return CxxCompiler(path, kind)

    return None


def _detect_compiler_kind(name: str) -> str:
    """Determine compiler kind from executable name."""
    name_lower = name.lower()
    if "cl" in name_lower and "clang" not in name_lower:
        return "msvc"
    if "clang" in name_lower:
        return "clang"
    return "gcc"


def get_warning_flags(kind: str, standard: str = "c++17") -> list[str]:
    """Get warning flags appropriate for the compiler kind."""
    if kind == "msvc":
        return [
            "/W4",
            "/WX",
            "/permissive-",
            "/Zc:__cplusplus",
            f"/std:{standard}",
            "/EHsc",
        ]
    else:
        return [
            "-Wall",
            "-Wextra",
            "-Wpedantic",
            "-Werror",
            "-Wconversion",
            "-Wshadow",
            "-Wnon-virtual-dtor",
            "-Wold-style-cast",
            "-Woverloaded-virtual",
            "-Wno-switch-bool",
            f"-std={standard}",
        ]


def get_check_flags(kind: str, out_dir: Path) -> list[str]:
    """Get flags for checking a translation unit without linking."""
    if kind == "msvc":
        return ["/c", f"/Fo{out_dir}\\"]
    else:
        return ["-fsyntax-only"]


@pytest.fixture(scope="session")
def cxx_compiler(request: pytest.FixtureRequest) -> CxxCompiler:
    requested = request.config.getoption("--cpp-compiler")
    compiler = detect_cxx_compiler(requested)
    if compiler is None:
        pytest.skip("No C++ compiler found")
    assert compiler is not None
    return compiler


@pytest.fixture(scope="session")
def cpp_include_path() -> Path:
    root = Path(__file__).parent.parent.parent
    return (root / "runtime" / "cpp" / "include").resolve()


@pytest.fixture(scope="session")
def cxx_has_std_format(
    cxx_compiler: CxxCompiler, tmp_path_factory: pytest.TempPathFactory
) -> bool:
    """Check whether the compiler provides a usable <format> in C++20 mode."""
    probe = tmp_path_factory.mktemp("std_format_probe") / "probe.cpp"
    probe.write_text(
        "#include <format>\n"
        "#include <string>\n"
        'int main() { return std::format("{}", 1).empty() ? 1 : 0; }\n'
    )

    cmd = [
        cxx_compiler.path,
        *get_warning_flags(cxx_compiler.kind, "c++20"),
        *get_check_flags(cxx_compiler.kind, probe.parent),
        str(probe),
    ]

    result = subprocess.run(
        cmd,
        check=False,
        capture_output=True,
        text=True,
        timeout=60,
    )
    return result.returncode == 0


@pytest.fixture
def cpp_output_dir(request: pytest.FixtureRequest) -> Path:
    return make_output_dir(request, "cpp")


@pytest.mark.parametrize(
    ("extra_args", "standard"),
    [
        pytest.param([], "c++17", id="default"),
        pytest.param(["--no-stream-op"], "c++17", id="no-stream-op"),
        pytest.param(["--char-ptr-constants"], "c++17", id="char-ptr-constants"),
        pytest.param(["--unscoped-enums"], "c++17", id="unscoped-enums"),
        pytest.param(["--access-functions"], "c++17", id="access-functions"),
        pytest.param(["--use-fmt"], "c++20", id="use-fmt"),
        pytest.param(["--header-only"], "c++17", id="header-only"),
        pytest.param(
            ["--header-only", "--header-ext=hpp", "--header-subdir=generated"],
            "c++17",
            id="header-only-custom-path",
        ),
        pytest.param(
            ["--header-only", "--inline-subdir=detail"],
            "c++17",
            id="header-only-inline-subdir",
        ),
        pytest.param(
            [
                "--header-only",
                "--header-subdir=generated",
                "--inline-subdir=impl/detail",
            ],
            "c++17",
            id="header-only-nested-inline-subdir",
        ),
        pytest.param(
            ["--inline-subdir=detail"], "c++17", id="cpp-inline-subdir-ignored"
        ),
    ],
)
def test_cpp(
    idl_file: Path,
    idl_compiler: Path,
    cxx_compiler: CxxCompiler,
    cxx_has_std_format: bool,
    cpp_output_dir: Path,
    cpp_include_path: Path,
    extra_args: list[str],
    standard: str,
) -> None:
    if standard == "c++20" and not cxx_has_std_format:
        pytest.skip("Compiler does not support std::format")

    generated_files = run_codegen(
        idl_compiler, idl_file, cpp_output_dir, "cpp-out", extra_args
    )
    if not generated_files:
        return

    source_files = [f for f in generated_files if f.suffix == ".cpp"]
    if "--header-only" in extra_args:
        assert not source_files
        probe = cpp_output_dir / "header_only.cpp"
        probe.write_text(
            "".join(
                f'#include "{header.relative_to(cpp_output_dir).as_posix()}"\n'
                for header in generated_files
                if header.suffix != ".ic"
            )
        )
        source_files = [probe]

    if not source_files:
        return

    warning_flags = get_warning_flags(cxx_compiler.kind, standard)
    check_flags = get_check_flags(cxx_compiler.kind, cpp_output_dir)

    if cxx_compiler.kind == "msvc":
        include_flags = [f"/I{cpp_include_path}", f"/I{cpp_output_dir}"]
    else:
        include_flags = [f"-I{cpp_include_path}", f"-I{cpp_output_dir}"]

    for source in source_files:
        cmd = [
            cxx_compiler.path,
            *warning_flags,
            *check_flags,
            *include_flags,
            str(source),
        ]

        result = subprocess.run(
            cmd,
            check=False,
            capture_output=True,
            text=True,
            timeout=60,
        )

        assert result.returncode == 0, (
            f"C++ compilation failed for {source}:\n"
            f"Command: {' '.join(cmd)}\n"
            f"stdout: {result.stdout}\n"
            f"stderr: {result.stderr}"
        )


def test_no_header_follow(
    corpus_dir: Path,
    idl_compiler: Path,
    cpp_output_dir: Path,
) -> None:
    idl_files = [
        corpus_dir / "no_header_follow_a.idl",
        corpus_dir / "no_header_follow_b.idl",
    ]
    expected_files = set(
        [
            "no_header_follow_a.h",
            "no_header_follow_a.cpp",
            "no_header_follow_b.h",
            "no_header_follow_b.cpp",
        ]
    )
    files = list_generated_files(
        idl_compiler, idl_files, cpp_output_dir, "cpp-out", ["--no-header-follow"]
    )
    files = set([file.name for file in files])
    assert files == expected_files
