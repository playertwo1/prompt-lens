"""Unit tests for scripts/precommit_android_lint.py."""

from __future__ import annotations

import io
import subprocess
import sys
import unittest
from pathlib import Path
from unittest import mock

SCRIPTS_DIR = Path(__file__).resolve().parent
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import precommit_android_lint  # noqa: E402


class TestBuildGradleCommand(unittest.TestCase):
    def test_windows_platforms_use_gradlew_bat(self) -> None:
        android_dir = Path("repo/android")
        expected = [
            str(android_dir / "gradlew.bat"),
            "spotlessCheck",
            "detekt",
            "--console=plain",
        ]
        for platform in ("win32", "msys", "cygwin"):
            with self.subTest(platform=platform):
                self.assertEqual(
                    precommit_android_lint.build_gradle_command(platform, android_dir=android_dir),
                    expected,
                )

    def test_unix_platforms_use_gradlew(self) -> None:
        android_dir = Path("repo/android")
        expected = [
            str(android_dir / "gradlew"),
            "spotlessCheck",
            "detekt",
            "--console=plain",
        ]
        for platform in ("linux", "darwin"):
            with self.subTest(platform=platform):
                self.assertEqual(
                    precommit_android_lint.build_gradle_command(platform, android_dir=android_dir),
                    expected,
                )


class TestMain(unittest.TestCase):
    def test_propagates_zero_exit_code_without_shell(self) -> None:
        android_dir = Path("repo/android")
        completed = subprocess.CompletedProcess(args=["gradlew.bat"], returncode=0)
        with mock.patch(
            "precommit_android_lint.subprocess.run",
            return_value=completed,
        ) as run_mock:
            exit_code = precommit_android_lint.main(platform="win32", android_dir=android_dir)

        self.assertEqual(exit_code, 0)
        run_mock.assert_called_once_with(
            [
                str(android_dir / "gradlew.bat"),
                "spotlessCheck",
                "detekt",
                "--console=plain",
            ],
            cwd=android_dir,
            check=False,
        )
        self.assertNotIn("shell", run_mock.call_args.kwargs)

    def test_propagates_nonzero_exit_code(self) -> None:
        android_dir = Path("repo/android")
        completed = subprocess.CompletedProcess(args=["gradlew"], returncode=1)
        with mock.patch(
            "precommit_android_lint.subprocess.run",
            return_value=completed,
        ) as run_mock:
            exit_code = precommit_android_lint.main(platform="linux", android_dir=android_dir)

        self.assertEqual(exit_code, 1)
        run_mock.assert_called_once_with(
            [
                str(android_dir / "gradlew"),
                "spotlessCheck",
                "detekt",
                "--console=plain",
            ],
            cwd=android_dir,
            check=False,
        )

    def test_missing_wrapper_returns_127(self) -> None:
        android_dir = Path("repo/android")
        stderr = io.StringIO()
        with (
            mock.patch(
                "precommit_android_lint.subprocess.run",
                side_effect=FileNotFoundError("No such file or directory"),
            ),
            mock.patch("sys.stderr", stderr),
        ):
            exit_code = precommit_android_lint.main(platform="linux", android_dir=android_dir)

        self.assertEqual(exit_code, 127)
        self.assertIn("gradlew", stderr.getvalue())


if __name__ == "__main__":
    unittest.main()
