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

import subprocess
import sys
from pathlib import Path

import pytest

from conftest import run_codegen

RUNTIME_SRC = Path(__file__).resolve().parents[2] / "runtime" / "python" / "src"

IMPORT_SCRIPT = """
import importlib
import sys

sys.path[:0] = sys.argv[1:3]
for module in sys.argv[3:]:
    importlib.import_module(module)
"""


@pytest.mark.parametrize(
    "extra_args",
    [
        pytest.param([], id="default"),
        pytest.param(["--no-rename"], id="no-rename"),
        pytest.param(["--py-typed"], id="py-typed"),
    ],
)
def test_python(
    idl_file: Path,
    idl_compiler: Path,
    output_dir: Path,
    extra_args: list[str],
) -> None:
    py_files = run_codegen(idl_compiler, idl_file, output_dir, "python-out", extra_args)
    if not py_files:
        return

    ruff_args = ["uvx", "ruff", "check", str(output_dir)]
    if "--no-rename" in extra_args:
        ruff_args += ["--ignore", "PYI042,PYI047"]

    result = subprocess.run(
        ruff_args,
        check=False,
        capture_output=True,
        text=True,
        timeout=60,
    )
    assert result.returncode == 0, f"ruff failed:\n{result.stdout}\n{result.stderr}"

    result = subprocess.run(
        [
            "uvx",
            "ty",
            "check",
            f"--extra-search-path={output_dir.parent}",
            f"--extra-search-path={RUNTIME_SRC}",
            str(output_dir),
        ],
        check=False,
        capture_output=True,
        text=True,
        timeout=60,
    )
    assert result.returncode == 0, f"ty failed:\n{result.stdout}\n{result.stderr}"

    modules = [
        ".".join(module_path(file.relative_to(output_dir.parent)))
        for file in py_files
        if file.suffix == ".py"
    ]
    result = subprocess.run(
        [
            sys.executable,
            "-I",
            "-c",
            IMPORT_SCRIPT,
            str(output_dir.parent.resolve()),
            str(RUNTIME_SRC),
            *modules,
        ],
        check=False,
        capture_output=True,
        text=True,
        timeout=60,
    )
    assert result.returncode == 0, f"import failed:\n{result.stdout}\n{result.stderr}"


def module_path(file: Path) -> tuple[str, ...]:
    parts = file.with_suffix("").parts
    return parts[:-1] if parts[-1] == "__init__" else parts
