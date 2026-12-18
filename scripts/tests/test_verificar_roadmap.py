#!/usr/bin/env python3
"""Testes unitários para scripts/verificar_roadmap.py (S0 e S4)."""

from __future__ import annotations

import io
import json
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import verificar_roadmap  # noqa: E402


def _run_cli(args: list[str]) -> tuple[int, str]:
    buf = io.StringIO()
    with redirect_stdout(buf):
        code = verificar_roadmap.main(args)
    return code, buf.getvalue()


class TestVerificarRoadmapS0(unittest.TestCase):
    def _make_minimal_repo(self, root: Path, *, broken_link: bool = False, missing_proof: bool = False) -> None:
        (root / "docs/roadmap/android").mkdir(parents=True, exist_ok=True)
        (root / "docs/qa/android").mkdir(parents=True, exist_ok=True)
        (root / "docs/qa/spec-kit").mkdir(parents=True, exist_ok=True)

        (root / "ROADMAP.md").write_text(
            "| Fatia | Resultado | Aceite | Estado |\n"
            "|---|---|---|---|\n"
            "| [S0](#s0) | Conferir | CPS0 | Não iniciada |\n",
            encoding="utf-8",
        )
        if not broken_link:
            (root / "docs/roadmap/android/A0-VIABILIDADE.md").write_text("# A0\n", encoding="utf-8")

        state = "Concluída" if missing_proof else "Não iniciada"
        (root / "docs/roadmap/V2-ANDROID.md").write_text(
            "| Fatia | Resultado | Aceite | Estado |\n"
            "|---|---|---|---|\n"
            f"| [A0](android/A0-VIABILIDADE.md) | Validar | CPA0 | {state} |\n",
            encoding="utf-8",
        )

    def test_s0_coherent_returns_0_and_is_deterministic(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self._make_minimal_repo(root)
            code1, out1 = _run_cli(["--root", str(root), "--json"])
            code2, out2 = _run_cli(["--root", str(root), "--json"])
            self.assertEqual(code1, 0)
            self.assertEqual(code2, 0)
            self.assertEqual(out1, out2)

    def test_s0_broken_link_returns_1_with_id(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self._make_minimal_repo(root, broken_link=True)
            code, out = _run_cli(["--root", str(root), "--json"])
            self.assertEqual(code, 1)
            data = json.loads(out)
            self.assertTrue(any(d["id"] == "A0" and d["type"] == "broken_link" for d in data["divergences"]))

    def test_s0_conclusion_without_proof_returns_1_with_id(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self._make_minimal_repo(root, missing_proof=True)
            code, out = _run_cli(["--root", str(root), "--json"])
            self.assertEqual(code, 1)
            data = json.loads(out)
            self.assertTrue(
                any(d["id"] == "A0" and d["type"] == "conclusion_without_proof" for d in data["divergences"])
            )


class TestVerificarMatrizS4(unittest.TestCase):
    VALID_MATRIX = (
        "# Matriz\n\n"
        "- **Revisão atual**: `rev-2`\n\n"
        "## Tarefas existentes\n"
        "- `A3a.1`\n"
        "- `A3a.2`\n"
        "- `A3a.3`\n\n"
        "| Requisito | ID de tarefa | Dependências | Caminhos de escrita | CP | Cenário | Prova por revisão | Estado |\n"
        "|---|---|---|---|---|---|---|---|\n"
        "| `R-1` | `A3a.1` | `-` | `src/a.kt` | `CPA3a` | `C1` | `rev-2: docs/qa/S2.md#c1` | `PASS` |\n"
        "| `R-2` | `A3a.2` | `-` | `src/b.kt` | `CPA3a` | `C2` | `rev-2: docs/qa/S2.md#c2` | `PASS` |\n"
        "| `R-3` | `A3a.3` | `A3a.1` | `src/a.kt` | `CPA3a` | `C3` | `rev-2: docs/qa/S2.md#c3` | `PASS` |\n"
    )

    def _run_mutation(self, content: str) -> tuple[int, dict]:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            matrix_file = root / "matriz.md"
            matrix_file.write_text(content, encoding="utf-8")
            before = matrix_file.read_text(encoding="utf-8")
            code, out = _run_cli(["--root", str(root), "--matriz", str(matrix_file), "--json"])
            after = matrix_file.read_text(encoding="utf-8")
            self.assertEqual(before, after, "O verificador não pode modificar arquivos de entrada")
            return code, json.loads(out)

    def test_s4_valid_matrix_returns_0(self) -> None:
        code, data = self._run_mutation(self.VALID_MATRIX)
        self.assertEqual(code, 0)
        self.assertEqual(data["errors"], [])

    def test_s4_missing_task_returns_1(self) -> None:
        mutated = self.VALID_MATRIX.replace("| `R-1` | `A3a.1` |", "| `R-1` | `-` |")
        code, data = self._run_mutation(mutated)
        self.assertEqual(code, 1)
        self.assertTrue(any(e["id"] == "R-1" and e["type"] == "missing_task" and e["line"] > 0 for e in data["errors"]))

    def test_s4_unknown_task_returns_1(self) -> None:
        mutated = self.VALID_MATRIX.replace("| `R-1` | `A3a.1` |", "| `R-1` | `A3a.99` |")
        code, data = self._run_mutation(mutated)
        self.assertEqual(code, 1)
        self.assertTrue(any(e["id"] == "R-1" and e["type"] == "unknown_task" and e["line"] > 0 for e in data["errors"]))

    def test_s4_dependency_cycle_returns_1(self) -> None:
        mutated = self.VALID_MATRIX.replace("| `R-1` | `A3a.1` | `-` |", "| `R-1` | `A3a.1` | `A3a.3` |")
        code, data = self._run_mutation(mutated)
        self.assertEqual(code, 1)
        self.assertTrue(any(e["type"] == "dependency_cycle" and e["line"] > 0 for e in data["errors"]))

    def test_s4_incompatible_parallelism_returns_1(self) -> None:
        mutated = self.VALID_MATRIX.replace("| `R-3` | `A3a.3` | `A3a.1` |", "| `R-3` | `A3a.3` | `-` |")
        code, data = self._run_mutation(mutated)
        self.assertEqual(code, 1)
        self.assertTrue(any(e["type"] == "incompatible_parallelism" and e["line"] > 0 for e in data["errors"]))

    def test_s4_pass_without_revision_proof_returns_1(self) -> None:
        mutated = self.VALID_MATRIX.replace("`rev-2: docs/qa/S2.md#c1`", "`rev-1: docs/qa/S2.md#c1`")
        code, data = self._run_mutation(mutated)
        self.assertEqual(code, 1)
        self.assertTrue(
            any(e["id"] == "R-1" and e["type"] == "pass_without_revision_proof" and e["line"] > 0 for e in data["errors"])
        )


if __name__ == "__main__":
    unittest.main()
