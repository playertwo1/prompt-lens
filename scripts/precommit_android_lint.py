#!/usr/bin/env python3
"""Cross-platform pre-commit runner for Android Spotless and Detekt checks."""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

WINDOWS_PLATFORMS = frozenset({"win32", "msys", "cygwin"})
REPO_ROOT = Path(__file__).resolve().parent.parent
ANDROID_DIR = REPO_ROOT / "android"


def build_gradle_command(platform: str, android_dir: Path = ANDROID_DIR) -> list[str]:
    """Build the Gradle Spotless + Detekt command for the given sys.platform."""
    if platform in WINDOWS_PLATFORMS:
        wrapper = str(android_dir / "gradlew.bat")
    else:
        wrapper = str(android_dir / "gradlew")

    return [
        wrapper,
        "spotlessCheck",
        "detekt",
        "--console=plain",
    ]


def main(platform: str | None = None, android_dir: Path = ANDROID_DIR) -> int:
    """Run Android Spotless and Detekt checks and return the Gradle exit code."""
    command = build_gradle_command(
        sys.platform if platform is None else platform,
        android_dir=android_dir,
    )
    try:
        completed = subprocess.run(command, cwd=android_dir, check=False)
    except FileNotFoundError:
        print(
            f"Gradle wrapper not found at {command[0]}; ensure android/gradlew(.bat) exists.",
            file=sys.stderr,
        )
        return 127
    return completed.returncode


if __name__ == "__main__":
    raise SystemExit(main())
