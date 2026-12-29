from pathlib import Path
import sys
import unittest

SCRIPTS_DIR = Path(__file__).resolve().parent
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import check_workflows


class CheckWorkflowsTest(unittest.TestCase):
    def test_valid_runner_and_reusable_caller_pass(self) -> None:
        workflow = """\
name: Example
on: [push]
jobs:
  build:
    runs-on: ubuntu-latest
    timeout-minutes: 15
    steps:
      - name: Checkout
        uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262 # v4.4.0
        with:
          persist-credentials: false
      - run: echo ok

  reusable:
    uses: ./.github/workflows/hygiene.yml
    permissions:
      contents: read
"""
        self.assertEqual(check_workflows.check_workflow_text(".github/workflows/ex.yml", workflow), [])

    def test_missing_timeout_minutes_fails(self) -> None:
        workflow = """\
name: Missing Timeout
on: [push]
jobs:
  lint:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262
        with:
          persist-credentials: false
"""
        violations = check_workflows.check_workflow_text(".github/workflows/ex.yml", workflow)
        self.assertEqual(len(violations), 1)
        self.assertIn("timeout-minutes", violations[0].message)
        self.assertIn("lint", violations[0].message)

    def test_missing_persist_credentials_fails(self) -> None:
        workflow = """\
name: Missing Persist
on: [push]
jobs:
  build:
    runs-on: ubuntu-latest
    timeout-minutes: 10
    steps:
      - name: Checkout
        uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262
"""
        violations = check_workflows.check_workflow_text(".github/workflows/ex.yml", workflow)
        self.assertEqual(len(violations), 1)
        self.assertIn("persist-credentials: false", violations[0].message)

    def test_persist_credentials_true_fails_without_opt_out(self) -> None:
        workflow = """\
name: Persist True
on: [push]
jobs:
  build:
    runs-on: ubuntu-latest
    timeout-minutes: 10
    steps:
      - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262
        with:
          persist-credentials: true
"""
        violations = check_workflows.check_workflow_text(".github/workflows/ex.yml", workflow)
        self.assertEqual(len(violations), 1)

    def test_explicit_opt_out_comment_allows_persisted_credentials(self) -> None:
        workflow = """\
name: Release Push
on: [workflow_dispatch]
jobs:
  tag:
    runs-on: ubuntu-latest
    timeout-minutes: 10
    steps:
      - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262
        # allow-persist-credentials: pushes annotated release tag
        with:
          persist-credentials: true
"""
        self.assertEqual(check_workflows.check_workflow_text(".github/workflows/ex.yml", workflow), [])

    def test_publish_permissions_require_environment(self) -> None:
        workflow = """\
name: Unprotected Publish
on: [push]
jobs:
  publish:
    runs-on: ubuntu-latest
    timeout-minutes: 15
    permissions:
      contents: write
      attestations: write
    steps:
      - run: echo publish
"""
        violations = check_workflows.check_workflow_text(".github/workflows/rel.yml", workflow)
        self.assertEqual(len(violations), 1)
        self.assertIn("environment:", violations[0].message)

    def test_android_signing_secrets_require_environment(self) -> None:
        workflow = """\
name: Unprotected Signing
on: [push]
jobs:
  build:
    runs-on: ubuntu-latest
    timeout-minutes: 30
    steps:
      - name: Sign
        env:
          ANDROID_KEYSTORE_BASE64: ${{ secrets.ANDROID_KEYSTORE_BASE64 }}
        run: echo sign
"""
        violations = check_workflows.check_workflow_text(".github/workflows/android.yml", workflow)
        self.assertEqual(len(violations), 1)
        self.assertIn("Android signing secrets", violations[0].message)
        self.assertIn("environment:", violations[0].message)

    def test_protected_publish_and_signing_job_passes(self) -> None:
        workflow = """\
name: Protected Release
on: [push]
jobs:
  publish:
    runs-on: ubuntu-latest
    timeout-minutes: 15
    environment: release-android
    permissions:
      contents: write
      attestations: write
    steps:
      - name: Sign
        env:
          ANDROID_KEYSTORE_BASE64: ${{ secrets.ANDROID_KEYSTORE_BASE64 }}
        run: echo sign
"""
        self.assertEqual(check_workflows.check_workflow_text(".github/workflows/android.yml", workflow), [])

    def test_repository_workflows_pass(self) -> None:
        repo_root = SCRIPTS_DIR.parent
        workflows_dir = repo_root / ".github" / "workflows"
        violations = check_workflows.check_workflows_dir(workflows_dir, repo_root=repo_root)
        self.assertEqual(violations, [])


if __name__ == "__main__":
    unittest.main()
