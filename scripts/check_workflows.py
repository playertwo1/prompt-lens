#!/usr/bin/env python3
"""Static validator for GitHub Actions workflow hardening.

Checks every workflow YAML under `.github/workflows/`:
1. Every runner job declaring `runs-on:` must declare `timeout-minutes:`.
   Reusable workflow caller jobs declaring `uses:` without `runs-on:` are skipped.
2. Every `actions/checkout` step must set `persist-credentials: false` under
   `with:`, unless an explicit `# allow-persist-credentials: <reason>` opt-out
   comment is present on the checkout step or its `with:` block.
3. Every job that grants `attestations: write`, grants `contents: write` in a
   release workflow or `publish` job, or references Android release signing
   secrets (`ANDROID_KEYSTORE_*`, `ANDROID_KEY_*`, `ANDROID_STORE_PASSWORD`),
   must declare `environment:`.
"""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
import re
import sys

OPT_OUT_MARKER = "allow-persist-credentials:"
JOB_HEADER_RE = re.compile(r"^([A-Za-z0-9_-]+):\s*(?:#.*)?$")
KEY_VALUE_RE = re.compile(r"^([A-Za-z0-9_-]+):\s*(.*)$")
SIGNING_SECRET_RE = re.compile(
    r"\bsecrets\.(ANDROID_KEYSTORE_[A-Z0-9_]+|ANDROID_KEY_[A-Z0-9_]+|ANDROID_STORE_PASSWORD)\b"
)


@dataclass(frozen=True)
class Violation:
    file: str
    line: int
    message: str

    def format_annotation(self) -> str:
        return f"::error file={self.file},line={self.line}::{self.message}"


def _indent_of(line: str) -> int:
    return len(line) - len(line.lstrip(" "))


def _strip_comment(value: str) -> str:
    # Strip trailing YAML comment if not quoted.
    if "#" in value:
        in_single = False
        in_double = False
        for idx, ch in enumerate(value):
            if ch == "'" and not in_double:
                in_single = not in_single
            elif ch == '"' and not in_single:
                in_double = not in_double
            elif ch == "#" and not in_single and not in_double:
                return value[:idx].strip()
    return value.strip()


def check_workflow_text(rel_path: str, text: str) -> list[Violation]:
    """Validate a single workflow YAML text and return any violations."""
    lines = text.splitlines()
    violations: list[Violation] = []

    jobs_indent: int | None = None
    in_jobs = False
    job_indent: int | None = None
    current_job: str | None = None
    current_job_line = 0
    job_has_runs_on = False
    job_has_timeout = False
    job_has_environment = False
    is_release_workflow = "release" in Path(rel_path).name.lower()
    job_has_contents_write = False
    job_has_attestations_write = False
    job_uses_signing_secret = False
    in_job_permissions = False
    job_permissions_indent: int | None = None

    in_steps = False
    steps_indent: int | None = None
    step_indent: int | None = None
    step_start_line = 0
    step_is_checkout = False
    step_has_persist_false = False
    step_has_opt_out = False
    in_step_with = False
    step_with_indent: int | None = None

    def flush_step() -> None:
        nonlocal step_is_checkout, step_has_persist_false, step_has_opt_out
        nonlocal in_step_with, step_with_indent
        if step_is_checkout and not step_has_persist_false and not step_has_opt_out:
            violations.append(
                Violation(
                    file=rel_path,
                    line=step_start_line,
                    message=(
                        f"Job '{current_job}' uses actions/checkout without "
                        "'with: persist-credentials: false' (add 'persist-credentials: false' "
                        f"or document '# {OPT_OUT_MARKER} <reason>')."
                    ),
                )
            )
        step_is_checkout = False
        step_has_persist_false = False
        step_has_opt_out = False
        in_step_with = False
        step_with_indent = None

    def flush_job() -> None:
        nonlocal current_job, job_has_runs_on, job_has_timeout
        nonlocal job_has_environment, job_has_contents_write, job_has_attestations_write
        nonlocal job_uses_signing_secret
        nonlocal in_job_permissions, job_permissions_indent
        nonlocal in_steps, steps_indent, step_indent
        flush_step()
        if current_job is not None and job_has_runs_on and not job_has_timeout:
            violations.append(
                Violation(
                    file=rel_path,
                    line=current_job_line,
                    message=(
                        f"Runner job '{current_job}' declares 'runs-on' without "
                        "'timeout-minutes'."
                    ),
                )
            )
        requires_release_env = job_has_attestations_write or (
            job_has_contents_write and (is_release_workflow or current_job == "publish")
        )
        if current_job is not None and (requires_release_env or job_uses_signing_secret) and not job_has_environment:
            reasons: list[str] = []
            if requires_release_env:
                reasons.append("grants release/publish write permissions")
            if job_uses_signing_secret:
                reasons.append("references Android signing secrets")
            violations.append(
                Violation(
                    file=rel_path,
                    line=current_job_line,
                    message=(
                        f"Job '{current_job}' {' and '.join(reasons)} without declaring "
                        "a protected 'environment:'."
                    ),
                )
            )
        current_job = None
        job_has_runs_on = False
        job_has_timeout = False
        job_has_environment = False
        job_has_contents_write = False
        job_has_attestations_write = False
        job_uses_signing_secret = False
        in_job_permissions = False
        job_permissions_indent = None
        in_steps = False
        steps_indent = None
        step_indent = None

    for idx, raw_line in enumerate(lines, start=1):
        stripped = raw_line.strip()
        if not stripped:
            continue

        indent = _indent_of(raw_line)

        if stripped.startswith("#"):
            if in_steps and step_is_checkout and OPT_OUT_MARKER in stripped:
                step_has_opt_out = True
            continue

        # Detect top-level `jobs:` section.
        if indent == 0:
            if stripped == "jobs:" or stripped.startswith("jobs: #"):
                in_jobs = True
                jobs_indent = 0
                continue
            if in_jobs:
                flush_job()
                in_jobs = False
            continue

        if not in_jobs:
            continue

        # Detect job definitions directly under `jobs:`.
        if job_indent is None and indent > (jobs_indent or 0):
            match = JOB_HEADER_RE.match(stripped)
            if match:
                job_indent = indent
                current_job = match.group(1)
                current_job_line = idx
                continue

        if job_indent is not None and indent == job_indent:
            match = JOB_HEADER_RE.match(stripped)
            if match:
                flush_job()
                current_job = match.group(1)
                current_job_line = idx
                continue

        if current_job is None:
            continue

        if SIGNING_SECRET_RE.search(raw_line):
            job_uses_signing_secret = True

        # Inside a job body.
        if in_job_permissions and job_permissions_indent is not None and indent <= job_permissions_indent:
            in_job_permissions = False
            job_permissions_indent = None

        if in_steps and steps_indent is not None and indent <= steps_indent:
            flush_step()
            in_steps = False
            steps_indent = None
            step_indent = None

        if not in_steps:
            kv = KEY_VALUE_RE.match(stripped)
            if kv:
                key = kv.group(1)
                val = _strip_comment(kv.group(2)).strip("'\"")
                if in_job_permissions:
                    if key == "contents" and val.lower() == "write":
                        job_has_contents_write = True
                    elif key == "attestations" and val.lower() == "write":
                        job_has_attestations_write = True
                elif key == "runs-on":
                    job_has_runs_on = True
                elif key == "timeout-minutes":
                    if val:
                        job_has_timeout = True
                elif key == "environment":
                    job_has_environment = True
                elif key == "permissions":
                    if val.lower() == "write-all":
                        job_has_contents_write = True
                        job_has_attestations_write = True
                    else:
                        in_job_permissions = True
                        job_permissions_indent = indent
                elif key == "steps":
                    in_steps = True
                    steps_indent = indent
            continue

        # Inside `steps:`.
        if stripped.startswith("- "):
            if step_indent is None or indent <= step_indent:
                flush_step()
                step_indent = indent
                step_start_line = idx
                step_rest = stripped[2:].strip()
                if OPT_OUT_MARKER in raw_line:
                    step_has_opt_out = True
                kv = KEY_VALUE_RE.match(step_rest)
                if kv and kv.group(1) == "uses":
                    uses_val = _strip_comment(kv.group(2)).strip("'\"")
                    if uses_val.startswith("actions/checkout@") or uses_val == "actions/checkout":
                        step_is_checkout = True
                continue

        if step_indent is None:
            continue

        if in_step_with and step_with_indent is not None and indent <= step_with_indent:
            in_step_with = False
            step_with_indent = None

        if OPT_OUT_MARKER in raw_line and step_is_checkout:
            step_has_opt_out = True

        kv = KEY_VALUE_RE.match(stripped)
        if not kv:
            continue

        key = kv.group(1)
        val = _strip_comment(kv.group(2)).strip("'\"")

        if not in_step_with:
            if key == "uses":
                if val.startswith("actions/checkout@") or val == "actions/checkout":
                    step_is_checkout = True
            elif key == "with" and step_is_checkout:
                in_step_with = True
                step_with_indent = indent
        else:
            if key == "persist-credentials" and val.lower() == "false":
                step_has_persist_false = True

    flush_job()
    return violations


def check_workflows_dir(workflows_dir: Path, repo_root: Path | None = None) -> list[Violation]:
    violations: list[Violation] = []
    if not workflows_dir.is_dir():
        return violations

    base = repo_root or workflows_dir.parent.parent
    files = sorted(
        p for p in workflows_dir.iterdir() if p.is_file() and p.suffix in {".yml", ".yaml"}
    )
    for path in files:
        try:
            rel = path.relative_to(base).as_posix()
        except ValueError:
            rel = path.as_posix()
        violations.extend(check_workflow_text(rel, path.read_text(encoding="utf-8")))
    return violations


def main(argv: list[str] | None = None) -> int:
    args = argv if argv is not None else sys.argv[1:]
    repo_root = Path(__file__).resolve().parent.parent
    workflows_dir = Path(args[0]) if args else repo_root / ".github" / "workflows"
    violations = check_workflows_dir(workflows_dir, repo_root=repo_root)
    if violations:
        for violation in violations:
            print(violation.format_annotation())
        return 1
    print(f"Workflow hardening checks passed for {workflows_dir}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
