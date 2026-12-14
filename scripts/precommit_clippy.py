#!/usr/bin/env python3
"""Cross-platform pre-commit runner for cargo clippy."""

from __future__ import annotations

import subprocess
import sys

WINDOWS_PLATFORMS = frozenset({"win32", "msys", "cygwin"})


def build_clippy_command(platform: str) -> list[str]:
    """Build the cargo clippy command matching CI for the given sys.platform."""
    if platform in WINDOWS_PLATFORMS:
        scope = ["--workspace"]
    else:
        scope = ["-p", "promptlens-core", "-p", "promptlens-platform"]

    return [
        "cargo",
        "clippy",
        *scope,
        "--all-targets",
        "--locked",
        "--",
        "-D",
        "warnings",
    ]


def main(platform: str | None = None) -> int:
    """Run cargo clippy for the current platform and return its exit code."""
    command = build_clippy_command(sys.platform if platform is None else platform)
    try:
        completed = subprocess.run(command, check=False)
    except FileNotFoundError:
        print(
            "cargo executable not found in PATH; install Rust/Cargo to run cargo-clippy.",
            file=sys.stderr,
        )
        return 127
    return completed.returncode


if __name__ == "__main__":
    raise SystemExit(main())
