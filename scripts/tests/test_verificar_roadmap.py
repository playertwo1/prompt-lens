#!/usr/bin/env python3
"""Testes unitários para scripts/verificar_roadmap.py (S0, S4, S6 e S7)."""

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


class TestContratosCampoS6(unittest.TestCase):
    BASE_WITH_CONTRACT = (
        "# Matriz com Contratos\n\n"
        "- **Revisão atual**: `rev-1`\n\n"
        "## Contratos de campo\n\n"
        "| Entidade | Campo | Mínimo | Máximo |\n"
        "|---|---|---|---|\n"
        "| `Sessao` | `retencaoDias` | 1 | 30 |\n"
        "| `Projeto` | `retencaoDias` | 1 | 90 |\n\n"
        "## Tarefas existentes\n"
        "- `T1`: `Projeto.retencaoDias = 60`\n"
        "- `T2`: `Sessao.retencaoDias` apenas referenciado\n\n"
        "| Requisito | ID de tarefa | Dependências | Caminhos de escrita | CP | Cenário | Prova por revisão | Estado |\n"
        "|---|---|---|---|---|---|---|---|\n"
        "| `R-1` | `T1` | `-` | `src/projeto.kt` | `CPS6` | `C1` | `rev-1: docs/qa/S6.md#c1` | `PASS` |\n"
        "| `R-2` | `T2` | `-` | `src/sessao.kt` | `CPS6` | `C2` | `rev-1: docs/qa/S6.md#c2` | `PASS` |\n"
    )

    def _run_matrix(self, content: str) -> tuple[int, dict]:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            matrix_file = root / "matriz_s6.md"
            matrix_file.write_text(content, encoding="utf-8")
            code, out = _run_cli(["--root", str(root), "--matriz", str(matrix_file), "--json"])
            return code, json.loads(out)

    def test_s6_qualified_in_range_and_bare_qualified_reference_pass(self) -> None:
        code, data = self._run_matrix(self.BASE_WITH_CONTRACT)
        self.assertEqual(code, 0)
        self.assertEqual(data["errors"], [])
        self.assertEqual(data["warnings"], [])
        by_entity = {c["entity"]: c for c in data["contracts"]}
        self.assertEqual(by_entity["Projeto"]["covered_by"], ["T1"])
        self.assertEqual(by_entity["Sessao"]["covered_by"], ["T2"])

    def test_s6_contradiction_sessao_60_fails_while_projeto_60_passes(self) -> None:
        mutated = self.BASE_WITH_CONTRACT.replace(
            "- `T2`: `Sessao.retencaoDias` apenas referenciado",
            "- `T2`: `Sessao.retencaoDias = 60`",
        )
        code, data = self._run_matrix(mutated)
        self.assertEqual(code, 1)
        contradictions = [e for e in data["errors"] if e["type"] == "field_contract_contradiction"]
        self.assertEqual(len(contradictions), 1)
        self.assertEqual(contradictions[0]["id"], "T2")
        self.assertIn("matriz_s6.md:", contradictions[0]["contract_excerpt"])
        self.assertIn("matriz_s6.md:", contradictions[0]["task_excerpt"])

    def test_s6_ambiguous_loose_field_fails_and_covers_neither(self) -> None:
        mutated = self.BASE_WITH_CONTRACT.replace(
            "- `T2`: `Sessao.retencaoDias` apenas referenciado",
            "- `T2`: usar `retencaoDias` sem qualificar",
        )
        code, data = self._run_matrix(mutated)
        self.assertEqual(code, 1)
        ambig = [e for e in data["errors"] if e["type"] == "ambiguous_field_reference"]
        self.assertEqual(len(ambig), 1)
        self.assertEqual(ambig[0]["id"], "T2")
        by_entity = {c["entity"]: c for c in data["contracts"]}
        self.assertEqual(by_entity["Sessao"]["covered_by"], [])

    def test_s6_unknown_field_fails_with_distinct_error(self) -> None:
        mutated = self.BASE_WITH_CONTRACT.replace(
            "- `T2`: `Sessao.retencaoDias` apenas referenciado",
            "- `T2`: `Sessao.campoInexistente = 10`",
        )
        code, data = self._run_matrix(mutated)
        self.assertEqual(code, 1)
        unk = [e for e in data["errors"] if e["type"] == "unknown_field"]
        self.assertEqual(len(unk), 1)
        self.assertIn("Sessao.campoInexistente", unk[0]["message"])
        self.assertIn("matriz_s6.md:", unk[0]["task_excerpt"])

    def test_s6_prose_limit_warns_without_failing(self) -> None:
        mutated = self.BASE_WITH_CONTRACT.replace(
            "- `T2`: `Sessao.retencaoDias` apenas referenciado",
            "- `T2`: `Sessao.retencaoDias` manter por no máximo 45 dias",
        )
        code, data = self._run_matrix(mutated)
        self.assertEqual(code, 0)
        self.assertEqual(data["errors"], [])
        self.assertEqual(len(data["warnings"]), 1)
        self.assertEqual(data["warnings"][0]["type"], "prose_limit_warning")
        self.assertIn("revisão humana", data["warnings"][0]["message"])


class TestConvergenciaS7(unittest.TestCase):
    CONVERGENCE_DOC = (
        "# Convergência CPS7\n\n"
        "| Cenário | Regra | Tarefa | Plataforma | Revisão | Código | Evidência | Estado |\n"
        "|---|---|---|---|---|---|---|---|\n"
        "| [x] `C1` | `R-1` | `A3a.1` | `android` | `rev-2` | `android/Foo.kt:10` | `docs/qa/E2.md#android: PASS (rev-2)` | `PASS` |\n"
        "| [x] `C1` | `R-1` | `A3a.1` | `windows` | `rev-2` | `crates/foo.rs:20` | `docs/qa/E2.md#android: PASS` | `[x]` |\n"
        "| `C2` | `R-2` | `A3a.2` | `android` | `rev-2` | `android/Bar.kt:5` | `docs/qa/E2.md#android: FAIL (rev-2)` | `FAIL` |\n"
    )

    def test_s7_windows_without_own_proof_stays_not_run_and_read_only_preserves_file(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            conv_file = root / "convergencia.md"
            conv_file.write_text(self.CONVERGENCE_DOC, encoding="utf-8")
            before = conv_file.read_text(encoding="utf-8")

            code, out = _run_cli(["--root", str(root), "--convergencia", str(conv_file), "--json"])
            after = conv_file.read_text(encoding="utf-8")
            self.assertEqual(before, after, "Modo padrão deve ser estritamente somente leitura")
            self.assertEqual(code, 1)

            data = json.loads(out)
            by_plat = {(it["cenario"], it["plataforma"]): it for it in data["items"]}
            self.assertEqual(by_plat[("C1", "android")]["classification"], "comprovado")
            self.assertEqual(by_plat[("C1", "android")]["platform_status"], "PASS")
            self.assertEqual(by_plat[("C1", "windows")]["classification"], "sem_evidencia")
            self.assertEqual(by_plat[("C1", "windows")]["platform_status"], "NOT_RUN")
            self.assertEqual(by_plat[("C2", "android")]["classification"], "divergente")
            # Ordenação por impacto: divergente (alto) antes de sem_evidencia (medio)
            self.assertEqual(data["proposals"][0]["key"], "C2|android|divergente")
            self.assertEqual(data["proposals"][1]["key"], "C1|windows|sem_evidencia")

    def test_s7_only_own_current_result_proves_a_row(self) -> None:
        classify = verificar_roadmap._classify_convergence_row

        def status(evidencia: str, estado: str = "PASS", codigo: str = "a.kt:1") -> str:
            return classify(
                plataforma="windows", revisao="rev-2", codigo=codigo, evidencia=evidencia, estado=estado
            )[1]

        self.assertEqual(status("E8.md#windows: PASS (rev-2)"), "PASS")
        self.assertEqual(status("E8.md"), "NOT_RUN", "link sem plataforma nem resultado não comprova")
        self.assertEqual(status("windows: token renovado (rev-2)"), "PARTIAL", "'ok' dentro de palavra não comprova")
        self.assertEqual(status("windows: PASS"), "PARTIAL", "sem revisão não comprova a atual")
        self.assertEqual(status("windows: PASS (rev-1)"), "STALE")
        self.assertEqual(status("android: PASS (rev-2); windows: NOT_RUN"), "NOT_RUN")
        self.assertEqual(status("android: PASS (rev-2) e windows"), "NOT_RUN")
        self.assertEqual(status("windows: PASS (rev-2)", estado="FAIL"), "FAIL")
        self.assertEqual(status("windows: PASS (rev-2)", codigo="-"), "PARTIAL")

    def test_s7_append_is_idempotent_and_deduplicates_across_rounds(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            conv_file = root / "convergencia.md"
            conv_file.write_text(self.CONVERGENCE_DOC, encoding="utf-8")

            code1, out1 = _run_cli([
                "--root", str(root),
                "--convergencia", str(conv_file),
                "--anexar", "C1|windows|sem_evidencia",
                "--json",
            ])
            self.assertEqual(code1, 0)
            data1 = json.loads(out1)
            self.assertEqual(data1["appended"], ["C1|windows|sem_evidencia"])

            after_first = conv_file.read_text(encoding="utf-8")
            self.assertIn("C1|windows|sem_evidencia", after_first)

            # Segunda rodada com a mesma chave não deve duplicar
            code2, out2 = _run_cli([
                "--root", str(root),
                "--convergencia", str(conv_file),
                "--anexar", "C1|windows|sem_evidencia",
                "--json",
            ])
            self.assertEqual(code2, 0)
            data2 = json.loads(out2)
            self.assertEqual(data2["appended"], [])
            self.assertEqual(data2["skipped_duplicates"], ["C1|windows|sem_evidencia"])
            self.assertEqual(after_first, conv_file.read_text(encoding="utf-8"))

    def test_s7_append_keeps_other_sections_and_line_endings(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            conv_file = Path(tmp) / "convergencia.md"
            doc = self.CONVERGENCE_DOC.replace("`C1`", "`abrir offline`") + (
                "\n## Propostas de correção\n\n- `antiga|web|parcial` texto\n\n## Histórico\n\nfica igual\n"
            )
            conv_file.write_bytes(doc.replace("\n", "\r\n").encode("utf-8"))
            key = "abrir offline|windows|sem_evidencia"
            args = ["--root", tmp, "--convergencia", str(conv_file), "--anexar", key, "--json"]
            _run_cli(args)
            first = conv_file.read_bytes()
            self.assertEqual(first.count(key.encode()), 1)
            self.assertLess(first.index(key.encode()), first.index("## Histórico".encode()))
            self.assertNotIn(b"\n", first.replace(b"\r\n", b""))
            _, out = _run_cli(args)
            self.assertEqual(json.loads(out)["skipped_duplicates"], [key])
            self.assertEqual(conv_file.read_bytes(), first)


if __name__ == "__main__":
    unittest.main()
