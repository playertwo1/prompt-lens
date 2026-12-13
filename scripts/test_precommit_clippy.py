"""Unit tests for scripts/precommit_clippy.py."""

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

import precommit_clippy  # noqa: E402


class TestBuildClippyCommand(unittest.TestCase):
    def test_windows_platforms_run_workspace_clippy(self) -> None:
        expected = [
            "cargo",
            "clippy",
            "--workspace",
            "--all-targets",
            "--locked",
            "--",
            "-D",
            "warnings",
        ]
        for platform in ("win32", "msys", "cygwin"):
            with self.subTest(platform=platform):
                self.assertEqual(precommit_clippy.build_clippy_command(platform), expected)

    def test_unix_platforms_run_portable_crates_clippy(self) -> None:
        expected = [
            "cargo",
            "clippy",
            "-p",
            "promptlens-core",
            "-p",
            "promptlens-platform",
            "--all-targets",
            "--locked",
            "--",
            "-D",
            "warnings",
        ]
        for platform in ("linux", "darwin"):
            with self.subTest(platform=platform):
                self.assertEqual(precommit_clippy.build_clippy_command(platform), expected)


class TestMain(unittest.TestCase):
    def test_propagates_zero_exit_code_without_shell(self) -> None:
        completed = subprocess.CompletedProcess(args=["cargo"], returncode=0)
        with mock.patch("precommit_clippy.subprocess.run", return_value=completed) as run_mock:
            exit_code = precommit_clippy.main(platform="win32")

        self.assertEqual(exit_code, 0)
        run_mock.assert_called_once_with(
            [
                "cargo",
                "clippy",
                "--workspace",
                "--all-targets",
                "--locked",
                "--",
                "-D",
                "warnings",
            ],
            check=False,
        )
        self.assertNotIn("shell", run_mock.call_args.kwargs)

    def test_propagates_nonzero_exit_code(self) -> None:
        completed = subprocess.CompletedProcess(args=["cargo"], returncode=101)
        with mock.patch("precommit_clippy.subprocess.run", return_value=completed) as run_mock:
            exit_code = precommit_clippy.main(platform="linux")

        self.assertEqual(exit_code, 101)
        run_mock.assert_called_once_with(
            [
                "cargo",
                "clippy",
                "-p",
                "promptlens-core",
                "-p",
                "promptlens-platform",
                "--all-targets",
                "--locked",
                "--",
                "-D",
                "warnings",
            ],
            check=False,
        )

    def test_missing_cargo_returns_127(self) -> None:
        stderr = io.StringIO()
        with (
            mock.patch(
                "precommit_clippy.subprocess.run",
                side_effect=FileNotFoundError("No such file or directory: 'cargo'"),
            ),
            mock.patch("sys.stderr", stderr),
        ):
            exit_code = precommit_clippy.main(platform="linux")

        self.assertEqual(exit_code, 127)
        self.assertIn("cargo", stderr.getvalue())


if __name__ == "__main__":
    unittest.main()
