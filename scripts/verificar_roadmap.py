#!/usr/bin/env python3
"""Verificador local somente leitura do ROADMAP.md, índices V1/V2 e matrizes S3."""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path
from typing import Any

CONCLUDED_KEYWORDS = ("concluída", "concluida", "validada", "aprovada", "pass")
FUTURE_KEYWORDS = ("não iniciada", "nao iniciada", "pendente", "bloqueada", "em andamento")


def git_tracked_files(root: Path) -> set[str] | None:
    """Retorna o conjunto de arquivos rastreados pelo Git (relativos a root), ou None se indisponível."""
    try:
        proc = subprocess.run(
            ["git", "ls-files", "-z"],
            cwd=str(root),
            capture_output=True,
            check=False,
        )
        if proc.returncode != 0:
            return None
        raw = proc.stdout.decode("utf-8", errors="replace")
        return {p.replace("\\", "/") for p in raw.split("\0") if p}
    except OSError:
        return None


def classify_state(state_text: str) -> str:
    lower = state_text.strip().lower()
    if any(k in lower for k in CONCLUDED_KEYWORDS):
        return "concluded"
    if any(k in lower for k in FUTURE_KEYWORDS):
        return "future"
    return "other"


def parse_qa_status(qa_path: Path) -> str | None:
    """Lê o estado explícito de um arquivo de QA sem inferir PASS pela existência."""
    if not qa_path.is_file():
        return None
    text = qa_path.read_text(encoding="utf-8", errors="replace")
    # Procura por marcadores explícitos de estado
    for line in text.splitlines():
        m = re.search(r"\bEstado\b[^:]*:\s*\*?\*?(PASS|FAIL|BLOCKED|NOT_RUN)\b", line, re.IGNORECASE)
        if m:
            return m.group(1).upper()
    if re.search(r"^\s*[-*]?\s*\*?\*?PASS\*?\*?\b", text, re.MULTILINE):
        return "PASS"
    if re.search(r"^\s*[-*]?\s*\*?\*?FAIL\*?\*?\b", text, re.MULTILINE):
        return "FAIL"
    if re.search(r"^\s*[-*]?\s*\*?\*?BLOCKED\*?\*?\b", text, re.MULTILINE):
        return "BLOCKED"
    if re.search(r"^\s*[-*]?\s*\*?\*?NOT_RUN\*?\*?\b", text, re.MULTILINE):
        return "NOT_RUN"
    return "UNKNOWN"


def check_file_status(root: Path, rel_path: str, tracked: set[str] | None) -> tuple[bool, bool | None]:
    full = root / rel_path
    exists = full.is_file()
    if not exists:
        return False, None
    if tracked is None:
        return True, None
    norm = rel_path.replace("\\", "/")
    return True, (norm in tracked)


def parse_markdown_table_links(
    file_path: Path,
    root: Path,
    track: str,
    tracked: set[str] | None,
) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    items: list[dict[str, Any]] = []
    divergences: list[dict[str, Any]] = []
    if not file_path.is_file():
        return items, divergences

    rel_source = file_path.relative_to(root).as_posix()
    base_dir = file_path.parent
    lines = file_path.read_text(encoding="utf-8", errors="replace").splitlines()

    for idx, line in enumerate(lines, start=1):
        if not line.strip().startswith("|"):
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) < 4:
            continue
        if cells[0].startswith("---") or cells[0].lower() in ("fatia", "fase", "id"):
            continue

        # Extrai ID e possível link na primeira célula ou última célula
        item_id = None
        target_rel: str | None = None

        m_link0 = re.search(r"\[([^\]]+)\]\(([^)]+)\)", cells[0])
        if m_link0:
            item_id = m_link0.group(1).strip()
            href = m_link0.group(2).strip()
            if not href.startswith("#") and not href.startswith("http"):
                target_rel = (base_dir / href).resolve().relative_to(root.resolve()).as_posix()
        else:
            item_id = re.sub(r"[`*]", "", cells[0]).strip()

        if not item_id or not re.match(r"^[APS]\d+[a-z]?$", item_id):
            continue

        # Verifica link na última célula (caso V1-STANDALONE.md)
        if target_rel is None and len(cells) >= 5:
            m_link_last = re.search(r"\[([^\]]+)\]\(([^)]+)\)", cells[-1])
            if m_link_last:
                href = m_link_last.group(2).strip()
                if not href.startswith("#") and not href.startswith("http"):
                    target_rel = (base_dir / href).resolve().relative_to(root.resolve()).as_posix()

        cp = cells[2] if len(cells) >= 3 else ""
        state = cells[3] if len(cells) >= 4 else ""

        target_exists = True
        target_tracked: bool | None = None
        if target_rel is not None:
            target_exists, target_tracked = check_file_status(root, target_rel, tracked)
            if not target_exists:
                divergences.append(
                    {
                        "id": item_id,
                        "type": "broken_link",
                        "file": rel_source,
                        "line": idx,
                        "message": f"Link quebrado para '{target_rel}'",
                    }
                )

        # Determina arquivo de QA esperado
        qa_rel: str | None = None
        if track == "S":
            qa_rel = f"docs/qa/spec-kit/{item_id}.md"
        elif track == "V2":
            qa_rel = f"docs/qa/android/{item_id}.md"

        qa_exists = False
        qa_tracked: bool | None = None
        qa_status: str | None = None
        if qa_rel is not None:
            qa_exists, qa_tracked = check_file_status(root, qa_rel, tracked)
            if qa_exists:
                qa_status = parse_qa_status(root / qa_rel)

        state_class = classify_state(state)
        proof_status = "ok"
        if state_class == "concluded":
            if track in ("S", "V2"):
                if not qa_exists or qa_status != "PASS":
                    proof_status = "conclusion_without_proof"
                    divergences.append(
                        {
                            "id": item_id,
                            "type": "conclusion_without_proof",
                            "file": rel_source,
                            "line": idx,
                            "message": f"Estado '{state}' sem prova PASS em '{qa_rel}'",
                        }
                    )
        elif state_class == "future":
            if not qa_exists:
                proof_status = "future_no_proof"

        items.append(
            {
                "id": item_id,
                "track": track,
                "source_file": rel_source,
                "source_line": idx,
                "checkpoint": cp,
                "index_state": state,
                "target_file": target_rel,
                "target_exists": target_exists if target_rel else None,
                "target_tracked": target_tracked,
                "qa_file": qa_rel,
                "qa_exists": qa_exists if qa_rel else None,
                "qa_tracked": qa_tracked,
                "qa_status": qa_status,
                "proof_status": proof_status,
            }
        )

    return items, divergences


def run_roadmap_check(root: Path) -> dict[str, Any]:
    tracked = git_tracked_files(root)
    all_items: list[dict[str, Any]] = []
    all_divergences: list[dict[str, Any]] = []

    roadmap = root / "ROADMAP.md"
    if not roadmap.is_file():
        all_divergences.append(
            {
                "id": "ROADMAP",
                "type": "missing_roadmap",
                "file": "ROADMAP.md",
                "line": 1,
                "message": "Arquivo ROADMAP.md não encontrado",
            }
        )
    else:
        s_items, s_divs = parse_markdown_table_links(roadmap, root, "S", tracked)
        all_items.extend(s_items)
        all_divergences.extend(s_divs)

    v1 = root / "docs/roadmap/V1-STANDALONE.md"
    if v1.is_file():
        v1_items, v1_divs = parse_markdown_table_links(v1, root, "V1", tracked)
        all_items.extend(v1_items)
        all_divergences.extend(v1_divs)

    v2 = root / "docs/roadmap/V2-ANDROID.md"
    if v2.is_file():
        v2_items, v2_divs = parse_markdown_table_links(v2, root, "V2", tracked)
        all_items.extend(v2_items)
        all_divergences.extend(v2_divs)

    all_items.sort(key=lambda x: (x["track"], x["source_line"], x["id"]))
    all_divergences.sort(key=lambda x: (x["file"], x["line"], x["id"], x["type"]))

    untracked_files = sorted(
        {
            p
            for item in all_items
            for p, ex, tr in (
                (item["target_file"], item["target_exists"], item["target_tracked"]),
                (item["qa_file"], item["qa_exists"], item["qa_tracked"]),
            )
            if p and ex and tr is False
        }
    )

    return {
        "ok": len(all_divergences) == 0,
        "items": all_items,
        "divergences": all_divergences,
        "untracked_local_files": untracked_files,
    }


def format_human_roadmap(report: dict[str, Any]) -> str:
    lines: list[str] = []
    lines.append(f"Itens verificados: {len(report['items'])}")
    lines.append(f"Divergências: {len(report['divergences'])}")
    lines.append(f"Arquivos locais não versionados: {len(report['untracked_local_files'])}")

    if report["untracked_local_files"]:
        lines.append("")
        lines.append("Arquivos locais não versionados (untracked):")
        for p in report["untracked_local_files"]:
            lines.append(f"  - {p}")

    if report["divergences"]:
        lines.append("")
        lines.append("Divergências encontradas:")
        for d in report["divergences"]:
            lines.append(f"  - [{d['id']}] {d['file']}:{d['line']} ({d['type']}): {d['message']}")

    return "\n".join(lines)


def _strip_md(text: str) -> str:
    return re.sub(r"[`*]", "", text).strip()


def _collect_known_tasks(root: Path, lines: list[str]) -> set[str] | None:
    """Coleta tarefas declaradas no próprio arquivo de matriz ou nos docs de fatia."""
    declared: set[str] = set()
    in_tasks_section = False
    for line in lines:
        if re.match(r"^##\s+Tarefas existentes", line.strip(), re.IGNORECASE):
            in_tasks_section = True
            continue
        if in_tasks_section:
            if line.strip().startswith("#"):
                break
            m = re.match(r"^\s*[-*]\s+`?([A-Za-z0-9_.-]+)`?", line)
            if m:
                declared.add(m.group(1))
    if declared:
        return declared

    # Fallback: coleta de docs/roadmap/android/*.md se existir
    android_dir = root / "docs/roadmap/android"
    if android_dir.is_dir():
        found: set[str] = set()
        for md in android_dir.glob("*.md"):
            for m in re.finditer(r"\b(A\d+[a-z]?\.\d+)\b", md.read_text(encoding="utf-8", errors="replace")):
                found.add(m.group(1))
        if found:
            return found
    return None


def _has_cycle(deps_map: dict[str, list[str]]) -> list[str]:
    state: dict[str, int] = {}  # 0=unvisited, 1=visiting, 2=done
    cycles: list[str] = []

    def dfs(node: str) -> bool:
        st = state.get(node, 0)
        if st == 1:
            return True
        if st == 2:
            return False
        state[node] = 1
        for nxt in deps_map.get(node, []):
            if dfs(nxt):
                cycles.append(node)
                return True
        state[node] = 2
        return False

    for n in sorted(deps_map):
        if state.get(n, 0) == 0:
            dfs(n)
    return cycles


def _reachable(deps_map: dict[str, list[str]], src: str, dst: str) -> bool:
    seen: set[str] = set()
    stack = list(deps_map.get(src, []))
    while stack:
        cur = stack.pop()
        if cur == dst:
            return True
        if cur not in seen:
            seen.add(cur)
            stack.extend(deps_map.get(cur, []))
    return False


def run_matrix_check(matrix_path: Path, root: Path) -> dict[str, Any]:
    if not matrix_path.is_file():
        return {
            "ok": False,
            "file": str(matrix_path),
            "errors": [
                {
                    "id": "MATRIZ",
                    "line": 1,
                    "type": "missing_file",
                    "message": f"Arquivo de matriz não encontrado: {matrix_path}",
                }
            ],
        }

    lines = matrix_path.read_text(encoding="utf-8", errors="replace").splitlines()
    known_tasks = _collect_known_tasks(root, lines)

    current_rev: str | None = None
    for line in lines:
        m_rev = re.search(r"Revis[aã]o atual\b[^:]*:\s*`?([A-Za-z0-9_.-]+)`?", line, re.IGNORECASE)
        if m_rev:
            current_rev = m_rev.group(1)
            break

    rows: list[dict[str, Any]] = []
    errors: list[dict[str, Any]] = []

    for idx, line in enumerate(lines, start=1):
        if not line.strip().startswith("|"):
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) < 8:
            continue
        if cells[0].startswith("---") or cells[0].lower() == "requisito":
            continue

        req = _strip_md(cells[0])
        task_raw = _strip_md(cells[1])
        task_id = task_raw.split()[0] if task_raw else ""
        deps_raw = _strip_md(cells[2])
        paths_raw = _strip_md(cells[3])
        proof_raw = cells[6]
        state_raw = _strip_md(cells[7]).upper()

        if not task_id or task_id in ("-", "PENDENTE", "N/A"):
            errors.append(
                {
                    "id": req,
                    "line": idx,
                    "type": "missing_task",
                    "message": f"Requisito '{req}' sem ID de tarefa",
                }
            )
            continue

        if known_tasks is not None and task_id not in known_tasks:
            errors.append(
                {
                    "id": req,
                    "line": idx,
                    "type": "unknown_task",
                    "message": f"Tarefa '{task_id}' inexistente",
                }
            )

        deps = [
            d.strip()
            for d in deps_raw.split(",")
            if d.strip() and d.strip() not in ("-", "N/A")
        ]
        paths = [
            p.strip()
            for p in paths_raw.split(",")
            if p.strip() and p.strip() not in ("-", "A_DEFINIR")
        ]

        if state_raw == "PASS":
            if current_rev:
                rev_ok = False
                for part in proof_raw.split(";"):
                    if current_rev in part and "PENDENTE" not in part.upper() and "REVALIDAR" not in part.upper():
                        rev_ok = True
                        break
                if not rev_ok:
                    errors.append(
                        {
                            "id": req,
                            "line": idx,
                            "type": "pass_without_revision_proof",
                            "message": f"PASS sem prova para a revisão atual '{current_rev}'",
                        }
                    )
            elif not proof_raw or proof_raw.strip() in ("-", "PENDENTE"):
                errors.append(
                    {
                        "id": req,
                        "line": idx,
                        "type": "pass_without_revision_proof",
                        "message": "PASS sem referência de prova",
                    }
                )

        rows.append(
            {
                "req": req,
                "task_id": task_id,
                "deps": deps,
                "paths": paths,
                "line": idx,
            }
        )

    deps_map = {r["task_id"]: r["deps"] for r in rows}
    cycle_nodes = _has_cycle(deps_map)
    if cycle_nodes:
        for r in rows:
            if r["task_id"] in cycle_nodes:
                errors.append(
                    {
                        "id": r["req"],
                        "line": r["line"],
                        "type": "dependency_cycle",
                        "message": f"Ciclo de dependências envolvendo '{r['task_id']}'",
                    }
                )

    # Paralelismo incompatível: tarefas sem relação de dependência escrevendo no mesmo caminho
    for i in range(len(rows)):
        for j in range(i + 1, len(rows)):
            a, b = rows[i], rows[j]
            shared = set(a["paths"]) & set(b["paths"])
            if not shared:
                continue
            if _reachable(deps_map, a["task_id"], b["task_id"]) or _reachable(
                deps_map, b["task_id"], a["task_id"]
            ):
                continue
            errors.append(
                {
                    "id": f"{a['req']},{b['req']}",
                    "line": b["line"],
                    "type": "incompatible_parallelism",
                    "message": (
                        f"Paralelismo incompatível entre '{a['task_id']}' e '{b['task_id']}' "
                        f"no caminho {sorted(shared)}"
                    ),
                }
            )

    errors.sort(key=lambda e: (e["line"], e["id"], e["type"]))
    return {
        "ok": len(errors) == 0,
        "file": str(matrix_path),
        "rows": len(rows),
        "errors": errors,
    }


def format_human_matrix(report: dict[str, Any]) -> str:
    lines = [f"Matriz: {report['file']}", f"Linhas verificadas: {report.get('rows', 0)}"]
    lines.append(f"Erros: {len(report['errors'])}")
    for e in report["errors"]:
        lines.append(f"  - [{e['id']}] linha {e['line']} ({e['type']}): {e['message']}")
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Verificador local somente leitura do roadmap.")
    parser.add_argument("--root", default=".", help="Diretório raiz do repositório")
    parser.add_argument("--json", action="store_true", help="Emite saída em JSON")
    parser.add_argument("--matriz", help="Valida uma tabela de rastreabilidade S3")
    args = parser.parse_args(argv)

    root = Path(args.root).resolve()
    if args.matriz:
        matrix_path = Path(args.matriz)
        if not matrix_path.is_absolute():
            matrix_path = root / matrix_path
        report = run_matrix_check(matrix_path, root)
        if args.json:
            print(json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True))
        else:
            print(format_human_matrix(report))
        return 0 if report["ok"] else 1

    report = run_roadmap_check(root)

    if args.json:
        print(json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True))
    else:
        print(format_human_roadmap(report))

    return 0 if report["ok"] else 1


if __name__ == "__main__":
    sys.exit(main())
