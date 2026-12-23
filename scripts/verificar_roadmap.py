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


def _display_path(file_path: Path, root: Path) -> str:
    try:
        return file_path.resolve().relative_to(root.resolve()).as_posix()
    except ValueError:
        return file_path.name


def _normalize_header(text: str) -> str:
    s = _strip_md(text).lower()
    for src, dst in (("í", "i"), ("á", "a"), ("â", "a"), ("ã", "a"), ("é", "e"), ("ê", "e"), ("ó", "o"), ("ô", "o"), ("ú", "u"), ("ç", "c")):
        s = s.replace(src, dst)
    return s


def _parse_number(raw: str) -> int | float | None:
    cleaned = _strip_md(raw).replace(",", ".")
    if not re.fullmatch(r"-?\d+(?:\.\d+)?", cleaned):
        return None
    val = float(cleaned)
    return int(val) if val.is_integer() else val


def _parse_contract_table(lines: list[str], file_display: str) -> tuple[list[dict[str, Any]], set[int]]:
    """Extrai contratos explícitos de campo (Entidade, Campo, Mínimo, Máximo) se a tabela existir."""
    contracts: list[dict[str, Any]] = []
    contract_lines: set[int] = set()

    i = 0
    while i < len(lines):
        line = lines[i]
        if not line.strip().startswith("|"):
            i += 1
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        norm_cells = [_normalize_header(c) for c in cells]
        if (
            len(norm_cells) >= 4
            and "entidade" in norm_cells
            and "campo" in norm_cells
            and "minimo" in norm_cells
            and "maximo" in norm_cells
        ):
            idx_ent = norm_cells.index("entidade")
            idx_fld = norm_cells.index("campo")
            idx_min = norm_cells.index("minimo")
            idx_max = norm_cells.index("maximo")
            contract_lines.add(i + 1)
            j = i + 1
            while j < len(lines) and lines[j].strip().startswith("|"):
                row_line = lines[j]
                row_no = j + 1
                contract_lines.add(row_no)
                row_cells = [c.strip() for c in row_line.strip().strip("|").split("|")]
                if len(row_cells) >= 4 and not row_cells[0].startswith("---"):
                    ent = _strip_md(row_cells[idx_ent])
                    fld = _strip_md(row_cells[idx_fld])
                    min_v = _parse_number(row_cells[idx_min])
                    max_v = _parse_number(row_cells[idx_max])
                    if ent and fld and min_v is not None and max_v is not None:
                        contracts.append(
                            {
                                "entity": ent,
                                "field": fld,
                                "min": min_v,
                                "max": max_v,
                                "file": file_display,
                                "line": row_no,
                                "excerpt": f"{file_display}:{row_no}: {row_line.strip()}",
                                "covered_by": set(),
                            }
                        )
                j += 1
            i = j
            continue
        i += 1

    return contracts, contract_lines


_FILE_EXTS = {
    "md", "py", "kt", "kts", "rs", "json", "toml", "txt", "yaml", "yml",
    "xml", "gradle", "java", "ts", "js", "html", "css", "sh", "ps1",
}


def _collect_task_snippets(
    lines: list[str],
    rows: list[dict[str, Any]],
    contract_lines: set[int],
    file_display: str,
) -> list[dict[str, Any]]:
    snippets: list[dict[str, Any]] = []
    task_ids = sorted({r["task_id"] for r in rows}, key=len, reverse=True)
    if not task_ids:
        return snippets

    row_by_line = {r["line"]: r for r in rows}
    tid_pattern = "|".join(re.escape(t) for t in task_ids)
    bullet_re = re.compile(rf"^\s*(?:[-*]\s+)?`?({tid_pattern})\b`?(?:\s*[:—–-]\s*|\s+)(.+)$")
    heading_re = re.compile(rf"^#+\s+`?({tid_pattern})\b`?")

    active_heading_task: str | None = None
    for idx, line in enumerate(lines, start=1):
        if idx in contract_lines:
            continue
        stripped = line.strip()
        if idx in row_by_line:
            r = row_by_line[idx]
            snippets.append(
                {
                    "task_id": r["task_id"],
                    "line": idx,
                    "text": stripped,
                    "excerpt": f"{file_display}:{idx}: {stripped}",
                }
            )
            continue
        if stripped.startswith("|"):
            continue
        m_head = heading_re.match(stripped)
        if m_head:
            active_heading_task = m_head.group(1)
            continue
        if stripped.startswith("#"):
            active_heading_task = None
            continue
        m_bullet = bullet_re.match(line)
        if m_bullet:
            snippets.append(
                {
                    "task_id": m_bullet.group(1),
                    "line": idx,
                    "text": stripped,
                    "excerpt": f"{file_display}:{idx}: {stripped}",
                }
            )
        elif active_heading_task and stripped:
            snippets.append(
                {
                    "task_id": active_heading_task,
                    "line": idx,
                    "text": stripped,
                    "excerpt": f"{file_display}:{idx}: {stripped}",
                }
            )
    return snippets


def _analyze_field_contracts(
    contracts: list[dict[str, Any]],
    snippets: list[dict[str, Any]],
) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    errors: list[dict[str, Any]] = []
    warnings: list[dict[str, Any]] = []
    if not contracts:
        return errors, warnings

    by_qual: dict[tuple[str, str], dict[str, Any]] = {(c["entity"], c["field"]): c for c in contracts}
    by_field: dict[str, list[dict[str, Any]]] = {}
    for c in contracts:
        by_field.setdefault(c["field"], []).append(c)
    known_entities = {c["entity"] for c in contracts}
    known_fields = {c["field"] for c in contracts}
    contract_table_ref = contracts[0]["excerpt"]

    qual_re = re.compile(r"(?<![/\\.])\b([A-Za-z_][A-Za-z0-9_]*)\.([A-Za-z_][A-Za-z0-9_]*)\b")
    range_re = re.compile(
        r"^\s*`?\s*(?:=|:)?\s*(?:(?:de|entre)\s+(-?\d+(?:\.\d+)?)\s+(?:a|e|\.\.)\s+(-?\d+(?:\.\d+)?)|(-?\d+(?:\.\d+)?)\s*\.\.\s*(-?\d+(?:\.\d+)?))",
        re.IGNORECASE,
    )
    single_val_re = re.compile(
        r"^\s*`?\s*(?:=|<=|>=|<|>|:|\bde\b|\bpara\b|\bcom\b|\bat[eé]\b)\s*\(?\s*(-?\d+(?:\.\d+)?)\b",
        re.IGNORECASE,
    )
    prose_limit_re = re.compile(
        r"\b(?:no\s+m[aá]ximo|m[aá]ximo\s+de|no\s+m[ií]nimo|m[ií]nimo\s+de|limite\s+de|at[eé]\s+\d+|entre\s+\d+\s+e\s+\d+)\b|\b\d+\s+dias?\b",
        re.IGNORECASE,
    )

    for snip in snippets:
        task_id = snip["task_id"]
        line_no = snip["line"]
        text = snip["text"]
        task_excerpt = snip["excerpt"]

        masked = list(text)
        has_qualified_value = False
        line_had_error = False

        for m in qual_re.finditer(text):
            ent, fld = m.group(1), m.group(2)
            if fld.lower() in _FILE_EXTS:
                continue
            tail = text[m.end():m.end() + 40]
            m_range = range_re.match(tail)
            m_val = single_val_re.match(tail) if not m_range else None
            is_candidate = (
                (ent, fld) in by_qual
                or ent in known_entities
                or fld in known_fields
                or m_range is not None
                or m_val is not None
            )
            if not is_candidate:
                continue

            for pos in range(m.start(), m.end()):
                masked[pos] = " "

            if (ent, fld) not in by_qual:
                line_had_error = True
                errors.append(
                    {
                        "id": task_id,
                        "line": line_no,
                        "type": "unknown_field",
                        "message": (
                            f"Campo inexistente '{ent}.{fld}' citado em '{task_id}'. "
                            f"Contrato: {contract_table_ref} | Tarefa: {task_excerpt}"
                        ),
                        "contract_excerpt": contract_table_ref,
                        "task_excerpt": task_excerpt,
                    }
                )
                continue

            contract = by_qual[(ent, fld)]
            if m_range:
                has_qualified_value = True
                v1 = _parse_number(m_range.group(1) or m_range.group(3))
                v2 = _parse_number(m_range.group(2) or m_range.group(4))
                vals = [v for v in (v1, v2) if v is not None]
                bad = [v for v in vals if v < contract["min"] or v > contract["max"]]
                if bad:
                    line_had_error = True
                    errors.append(
                        {
                            "id": task_id,
                            "line": line_no,
                            "type": "field_contract_contradiction",
                            "message": (
                                f"Contradição para '{ent}.{fld}' em '{task_id}': intervalo {vals} "
                                f"viola [{contract['min']}, {contract['max']}]. "
                                f"Contrato: {contract['excerpt']} | Tarefa: {task_excerpt}"
                            ),
                            "contract_excerpt": contract["excerpt"],
                            "task_excerpt": task_excerpt,
                        }
                    )
                else:
                    contract["covered_by"].add(task_id)
            elif m_val:
                has_qualified_value = True
                val = _parse_number(m_val.group(1))
                if val is not None and (val < contract["min"] or val > contract["max"]):
                    line_had_error = True
                    errors.append(
                        {
                            "id": task_id,
                            "line": line_no,
                            "type": "field_contract_contradiction",
                            "message": (
                                f"Contradição para '{ent}.{fld}' em '{task_id}': valor {val} "
                                f"viola [{contract['min']}, {contract['max']}]. "
                                f"Contrato: {contract['excerpt']} | Tarefa: {task_excerpt}"
                            ),
                            "contract_excerpt": contract["excerpt"],
                            "task_excerpt": task_excerpt,
                        }
                    )
                else:
                    contract["covered_by"].add(task_id)
            else:
                # Referência simples cobre o campo sem redefinir o intervalo
                contract["covered_by"].add(task_id)

        masked_text = "".join(masked)
        for m_tok in re.finditer(r"\b([A-Za-z_][A-Za-z0-9_]*)\b", masked_text):
            tok = m_tok.group(1)
            if tok in by_field:
                line_had_error = True
                candidates = "; ".join(c["excerpt"] for c in by_field[tok])
                errors.append(
                    {
                        "id": task_id,
                        "line": line_no,
                        "type": "ambiguous_field_reference",
                        "message": (
                            f"Referência ambígua ao campo '{tok}' sem entidade em '{task_id}': não cobre nenhum contrato. "
                            f"Contratos: {candidates} | Tarefa: {task_excerpt}"
                        ),
                        "contract_excerpt": candidates,
                        "task_excerpt": task_excerpt,
                    }
                )

        if not has_qualified_value and not line_had_error and prose_limit_re.search(text):
            warnings.append(
                {
                    "id": task_id,
                    "line": line_no,
                    "type": "prose_limit_warning",
                    "message": (
                        f"Limite em prosa livre em '{task_id}'; sugerida revisão humana. "
                        f"Contrato: {contract_table_ref} | Tarefa: {task_excerpt}"
                    ),
                    "contract_excerpt": contract_table_ref,
                    "task_excerpt": task_excerpt,
                }
            )

    return errors, warnings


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

    file_display = _display_path(matrix_path, root)
    contracts, contract_lines = _parse_contract_table(lines, file_display)

    rows: list[dict[str, Any]] = []
    errors: list[dict[str, Any]] = []

    for idx, line in enumerate(lines, start=1):
        if idx in contract_lines:
            continue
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

    warnings: list[dict[str, Any]] = []
    if contracts:
        snippets = _collect_task_snippets(lines, rows, contract_lines, file_display)
        c_errors, warnings = _analyze_field_contracts(contracts, snippets)
        errors.extend(c_errors)

    errors.sort(key=lambda e: (e["line"], e["id"], e["type"]))
    warnings.sort(key=lambda w: (w["line"], w["id"], w["type"]))

    result: dict[str, Any] = {
        "ok": len(errors) == 0,
        "file": str(matrix_path),
        "rows": len(rows),
        "errors": errors,
    }
    if contracts:
        result["warnings"] = warnings
        result["contracts"] = [
            {
                "entity": c["entity"],
                "field": c["field"],
                "min": c["min"],
                "max": c["max"],
                "file": c["file"],
                "line": c["line"],
                "covered_by": sorted(c["covered_by"]),
            }
            for c in contracts
        ]
    return result


def format_human_matrix(report: dict[str, Any]) -> str:
    lines = [f"Matriz: {report['file']}", f"Linhas verificadas: {report.get('rows', 0)}"]
    lines.append(f"Erros: {len(report['errors'])}")
    for e in report["errors"]:
        lines.append(f"  - [{e['id']}] linha {e['line']} ({e['type']}): {e['message']}")
    warnings = report.get("warnings") or []
    if warnings:
        lines.append(f"Avisos (revisão humana): {len(warnings)}")
        for w in warnings:
            lines.append(f"  - [{w['id']}] linha {w['line']} ({w['type']}): {w['message']}")
    return "\n".join(lines)


_KNOWN_PLATFORMS = ("android", "windows", "ios", "macos", "linux", "web")
_IMPACT_RANK = {
    "alto": 0, "alta": 0, "high": 0,
    "medio": 1, "médio": 1, "media": 1, "média": 1, "medium": 1,
    "baixo": 2, "baixa": 2, "low": 2,
}
_CLASS_RANK = {"divergente": 0, "sem_evidencia": 1, "parcial": 2, "comprovado": 3}


_PROPOSALS_HEADING = re.compile(r"^##\s+Propostas\s+de\s+corre", re.IGNORECASE)


def _proposal_section(lines: list[str]) -> tuple[int, int] | None:
    """Início e fim (exclusivo) de '## Propostas de correção'."""
    start = next((i for i, line in enumerate(lines) if _PROPOSALS_HEADING.match(line)), None)
    if start is None:
        return None
    end = next((i for i in range(start + 1, len(lines)) if re.match(r"^#{1,2}\s", lines[i])), len(lines))
    return start, end


def _extract_existing_proposal_keys(text: str) -> set[str]:
    """Chaves já registradas. O próprio script grava cada uma como '- `chave`'."""
    lines = text.splitlines()
    section = _proposal_section(lines)
    if section is None:
        return set()
    return {m.group(1) for line in lines[section[0] : section[1]] if (m := re.match(r"^-\s+`([^`]+)`", line))}


def _classify_convergence_row(
    *,
    plataforma: str,
    revisao: str,
    codigo: str,
    evidencia: str,
    estado: str,
) -> tuple[str, str]:
    """Só a evidência que cita a própria plataforma conta. A coluna Estado nunca comprova, só pode desmentir."""
    has_code = bool(codigo and codigo.upper() not in ("-", "PENDENTE", "N/A", "AUSENTE"))

    def has(word: str, text: str) -> bool:
        return re.search(rf"(?<!\w){re.escape(word)}(?!\w)", text, re.IGNORECASE) is not None

    entries = [part.strip() for part in evidencia.split(";") if part.strip()]
    own = [
        entry
        for entry in entries
        if has(plataforma, entry) and not any(p != plataforma and has(p, entry) for p in _KNOWN_PLATFORMS)
    ]
    ran = [e for e in own if not has("NOT_RUN", e) and not re.search(r"sem\s+(?:execu|evid)", e, re.IGNORECASE)]
    if any(has(word, text) for text in [*ran, estado] for word in ("FAIL", "FALHOU", "divergente")):
        return "divergente", "FAIL"
    if not ran:
        return "sem_evidencia", "NOT_RUN"

    current = [e for e in ran if revisao and has(revisao, e)]
    if not current:
        stale = any(re.search(r"\brev-\w+|\b[0-9a-f]{7,40}\b", e, re.IGNORECASE) for e in ran)
        return ("divergente", "STALE") if stale else ("parcial", "PARTIAL")
    if has_code and any(has("PASS", e) or has("aprovado", e) for e in current):
        return "comprovado", "PASS"
    return "parcial", "PARTIAL"


def run_convergence_check(
    conv_path: Path,
    root: Path,
    append_keys: list[str] | None = None,
) -> dict[str, Any]:
    if not conv_path.is_file():
        return {
            "ok": False,
            "file": str(conv_path),
            "items": [],
            "proposals": [],
            "appended": [],
            "skipped_duplicates": [],
            "errors": [
                {
                    "id": "CONVERGENCIA",
                    "line": 1,
                    "type": "missing_file",
                    "message": f"Arquivo de convergência não encontrado: {conv_path}",
                }
            ],
        }

    raw_text = conv_path.read_bytes().decode("utf-8")
    lines = raw_text.splitlines()
    file_display = _display_path(conv_path, root)
    existing_keys = _extract_existing_proposal_keys(raw_text)

    items: list[dict[str, Any]] = []
    errors: list[dict[str, Any]] = []

    i = 0
    while i < len(lines):
        line = lines[i]
        if not line.strip().startswith("|"):
            i += 1
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        norm = [_normalize_header(c) for c in cells]
        if "cenario" in norm and "plataforma" in norm and "evidencia" in norm:
            idx_cen = norm.index("cenario")
            idx_reg = norm.index("regra") if "regra" in norm else -1
            idx_tar = norm.index("tarefa") if "tarefa" in norm else -1
            idx_plat = norm.index("plataforma")
            idx_rev = norm.index("revisao") if "revisao" in norm else -1
            idx_cod = norm.index("codigo") if "codigo" in norm else -1
            idx_ev = norm.index("evidencia")
            idx_est = norm.index("estado") if "estado" in norm else -1
            idx_imp = norm.index("impacto") if "impacto" in norm else -1

            j = i + 1
            while j < len(lines) and lines[j].strip().startswith("|"):
                row_line = lines[j]
                row_no = j + 1
                rc = [c.strip() for c in row_line.strip().strip("|").split("|")]
                if len(rc) > max(idx_cen, idx_plat, idx_ev) and not rc[0].startswith("---"):
                    cen_raw = rc[idx_cen]
                    est_raw = rc[idx_est] if 0 <= idx_est < len(rc) else ""
                    checkbox_marked = bool(re.search(r"\[x\]", cen_raw + " " + est_raw, re.IGNORECASE))
                    cenario = _strip_md(re.sub(r"\[[xX ]\]", "", cen_raw)).strip()
                    regra = _strip_md(rc[idx_reg]) if 0 <= idx_reg < len(rc) else ""
                    tarefa = _strip_md(rc[idx_tar]) if 0 <= idx_tar < len(rc) else ""
                    plataforma = _strip_md(rc[idx_plat]).lower()
                    revisao = _strip_md(rc[idx_rev]) if 0 <= idx_rev < len(rc) else ""
                    codigo = _strip_md(rc[idx_cod]) if 0 <= idx_cod < len(rc) else ""
                    evidencia = _strip_md(rc[idx_ev])
                    estado = _strip_md(est_raw)
                    imp_raw = _strip_md(rc[idx_imp]).lower() if 0 <= idx_imp < len(rc) else ""

                    classification, platform_status = _classify_convergence_row(
                        plataforma=plataforma,
                        revisao=revisao,
                        codigo=codigo,
                        evidencia=evidencia,
                        estado=estado,
                    )
                    if not imp_raw:
                        impact = "alto" if classification == "divergente" else ("medio" if classification in ("sem_evidencia", "parcial") else "baixo")
                    else:
                        impact = imp_raw

                    sources = [f"{file_display}:{row_no}"]
                    if codigo and codigo not in ("-", "PENDENTE", "N/A"):
                        sources.append(f"código: {codigo}")
                    if evidencia and evidencia not in ("-", "PENDENTE", "N/A"):
                        sources.append(f"evidência: {evidencia}")

                    items.append(
                        {
                            "line": row_no,
                            "cenario": cenario,
                            "regra": regra,
                            "tarefa": tarefa,
                            "plataforma": plataforma,
                            "revisao": revisao,
                            "codigo": codigo,
                            "evidencia": evidencia,
                            "checkbox_marked": checkbox_marked,
                            "classification": classification,
                            "platform_status": platform_status,
                            "impact": impact,
                            "sources": sources,
                        }
                    )
                j += 1
            i = j
            continue
        i += 1

    items.sort(
        key=lambda it: (
            _IMPACT_RANK.get(it["impact"], 1),
            _CLASS_RANK.get(it["classification"], 9),
            it["cenario"],
            it["plataforma"],
            it["line"],
        )
    )

    proposals: list[dict[str, Any]] = []
    seen_keys: set[str] = set()
    for it in items:
        if it["classification"] == "comprovado":
            continue
        key = f"{it['cenario']}|{it['plataforma']}|{it['classification']}"
        if key in seen_keys:
            continue
        seen_keys.add(key)

        if it["classification"] == "sem_evidencia":
            action = (
                f"Executar e registrar evidência própria de `{it['plataforma']}` para `{it['cenario']}` "
                f"(status atual: {it['platform_status']})."
            )
        elif it["classification"] == "divergente":
            action = (
                f"Investigar divergência em `{it['cenario']}` ({it['plataforma']}) na revisão `{it['revisao']}` "
                f"e atualizar código/evidência."
            )
        else:
            action = (
                f"Completar vínculo código+evidência de `{it['cenario']}` em `{it['plataforma']}`."
            )

        proposals.append(
            {
                "key": key,
                "cenario": it["cenario"],
                "regra": it["regra"],
                "tarefa": it["tarefa"],
                "plataforma": it["plataforma"],
                "classification": it["classification"],
                "platform_status": it["platform_status"],
                "impact": it["impact"],
                "sources": it["sources"],
                "proposal": action,
                "already_open": key in existing_keys,
            }
        )

    appended: list[str] = []
    skipped_duplicates: list[str] = []
    if append_keys:
        prop_by_key = {p["key"]: p for p in proposals}
        to_write: list[dict[str, Any]] = []
        for req_key in append_keys:
            if req_key not in prop_by_key:
                errors.append(
                    {
                        "id": req_key,
                        "line": 1,
                        "type": "unknown_proposal_key",
                        "message": f"Chave de proposta não encontrada: '{req_key}'",
                    }
                )
                continue
            if req_key in existing_keys or req_key in {p["key"] for p in to_write}:
                skipped_duplicates.append(req_key)
                continue
            to_write.append(prop_by_key[req_key])

        if to_write and not errors:
            new_lines = [
                f"- `{p['key']}` [{p['impact'].upper()}] ({p['platform_status']}): {p['proposal']} Fontes: {', '.join(p['sources'])}"
                for p in to_write
            ]
            out = raw_text.splitlines()
            section = _proposal_section(out)
            if section is None:
                out += ["", "## Propostas de correção", "", *new_lines]
            else:
                at = section[1]
                while not out[at - 1].strip():
                    at -= 1
                out[at:at] = new_lines
            newline = "\r\n" if "\r\n" in raw_text else "\n"
            conv_path.write_bytes((newline.join(out) + newline).encode("utf-8"))
            appended = [p["key"] for p in to_write]

    if append_keys:
        ok = len(errors) == 0
    else:
        ok = len(proposals) == 0 and len(errors) == 0

    return {
        "ok": ok,
        "file": str(conv_path),
        "items": items,
        "proposals": proposals,
        "appended": appended,
        "skipped_duplicates": skipped_duplicates,
        "errors": errors,
    }


def format_human_convergence(report: dict[str, Any]) -> str:
    lines = [
        f"Convergência: {report['file']}",
        f"Itens verificados: {len(report['items'])}",
        f"Propostas: {len(report['proposals'])}",
    ]
    for it in report["items"]:
        lines.append(
            f"  - [{it['cenario']}|{it['plataforma']}] {it['classification']} "
            f"(status={it['platform_status']}, impacto={it['impact']}) — {', '.join(it['sources'])}"
        )
    if report["proposals"]:
        lines.append("")
        lines.append("Propostas de correção (somente leitura; use --anexar <chave> para registrar):")
        for p in report["proposals"]:
            dup_tag = " [JÁ ABERTA]" if p["already_open"] else ""
            lines.append(f"  - {p['key']}{dup_tag}: {p['proposal']}")
    if report["appended"]:
        lines.append("")
        lines.append(f"Anexadas: {', '.join(report['appended'])}")
    if report["skipped_duplicates"]:
        lines.append(f"Ignoradas (duplicadas): {', '.join(report['skipped_duplicates'])}")
    for e in report["errors"]:
        lines.append(f"  - ERRO [{e['id']}]: {e['message']}")
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Verificador local somente leitura do roadmap.")
    parser.add_argument("--root", default=".", help="Diretório raiz do repositório")
    parser.add_argument("--json", action="store_true", help="Emite saída em JSON")
    parser.add_argument("--matriz", help="Valida uma tabela de rastreabilidade S3")
    parser.add_argument("--convergencia", help="Audita convergência entre entrega, código e evidência (S7)")
    parser.add_argument(
        "--anexar",
        action="append",
        help="Chave estável de proposta aprovada para anexar em --convergencia (ex.: C1|windows|sem_evidencia)",
    )
    args = parser.parse_args(argv)

    root = Path(args.root).resolve()
    if args.convergencia:
        conv_path = Path(args.convergencia)
        if not conv_path.is_absolute():
            conv_path = root / conv_path
        report = run_convergence_check(conv_path, root, append_keys=args.anexar)
        if args.json:
            print(json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True))
        else:
            print(format_human_convergence(report))
        return 0 if report["ok"] else 1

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
