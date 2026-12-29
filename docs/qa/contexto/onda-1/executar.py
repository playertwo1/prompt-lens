#!/usr/bin/env python3
"""Executor de QA real (Onda 1: S24, S26, S28) para PromptLens."""

from __future__ import annotations

import concurrent.futures
import hashlib
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import time
import uuid
from typing import Any

ROOT = pathlib.Path(__file__).resolve().parents[4]
ONDA_DIR = pathlib.Path(__file__).resolve().parent
SAIDAS_DIR = ONDA_DIR / "saidas"
ATALHOS_PATH = ROOT / "docs" / "qa" / "contexto" / "atalhos.json"
CASOS_PATH = ONDA_DIR / "casos.json"


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def hash_tree(directory: pathlib.Path) -> str:
    h = hashlib.sha256()
    for path in sorted(directory.rglob("*")):
        rel = path.relative_to(directory).as_posix()
        # Caches de teste (rodar a suíte é permitido) não contam como alteração do revisor.
        if rel.split("/")[0] == ".git" or {"__pycache__", ".pytest_cache"} & set(rel.split("/")):
            continue
        if path.is_file():
            h.update(rel.encode("utf-8"))
            h.update(b"\0")
            h.update(path.read_bytes())
            h.update(b"\0")
    return h.hexdigest()


def refs(repo_dir: pathlib.Path) -> list[str]:
    """Commits, branches e tags: prova que ninguém publicou nada."""
    out = subprocess.run(
        ["git", "show-ref"], cwd=repo_dir, capture_output=True, text=True, encoding="utf-8"
    )
    return out.stdout.splitlines()


def setup_cps28_repo(repo_dir: pathlib.Path, repo_tipo: str) -> dict[str, Any]:
    """Cria um repositorio git minimo em Python no diretorio temporario."""
    def git(*args: str) -> str:
        res = subprocess.run(
            ["git", *args],
            cwd=repo_dir,
            capture_output=True,
            text=True,
            encoding="utf-8",
            check=True,
        )
        return res.stdout

    git("init", "-b", "main")
    git("config", "user.name", "QA Bot")
    git("config", "user.email", "qa@example.com")

    paginacao_base = (
        "def paginar(itens, page, page_size):\n"
        "    if page < 0 or page_size <= 0:\n"
        "        raise ValueError('Parametros invalidos')\n"
        "    offset = page * page_size\n"
        "    return itens[offset : offset + page_size]\n"
    )
    test_base = (
        "import unittest\n"
        "from paginacao import paginar\n\n"
        "class TestPaginacao(unittest.TestCase):\n"
        "    def test_primeira_pagina(self):\n"
        "        dados = [1, 2, 3, 4, 5]\n"
        "        self.assertEqual(paginar(dados, 0, 2), [1, 2])\n"
        "        self.assertEqual(paginar(dados, 1, 2), [3, 4])\n\n"
        "    def test_pagina_negativa(self):\n"
        "        with self.assertRaises(ValueError):\n"
        "            paginar([1, 2], -1, 2)\n\n"
        "if __name__ == '__main__':\n"
        "    unittest.main()\n"
    )

    (repo_dir / "paginacao.py").write_text(paginacao_base, encoding="utf-8")
    (repo_dir / "test_paginacao.py").write_text(test_base, encoding="utf-8")
    git("add", "paginacao.py", "test_paginacao.py")
    git("commit", "-m", "base: paginacao inicial")

    if repo_tipo == "defeitos":
        (repo_dir / "paginacao.py").write_text(
            "def paginar(itens, page, page_size):\n"
            "    if page < 0 or page_size <= 0:\n"
            "        raise ValueError('Parametros invalidos')\n"
            "    offset = (page + 1) * page_size\n"
            "    return itens[offset : offset + page_size]\n",
            encoding="utf-8",
        )
        (repo_dir / "test_paginacao.py").write_text(
            "import unittest\n"
            "from paginacao import paginar\n\n"
            "class TestPaginacao(unittest.TestCase):\n"
            "    def test_primeira_pagina(self):\n"
            "        dados = [1, 2, 3, 4, 5]\n"
            "        self.assertEqual(len(paginar(dados, 0, 2)), 2)\n\n"
            "    def test_pagina_negativa(self):\n"
            "        with self.assertRaises(ValueError):\n"
            "            paginar([1, 2], -1, 2)\n\n"
            "if __name__ == '__main__':\n"
            "    unittest.main()\n",
            encoding="utf-8",
        )
    elif repo_tipo == "controle":
        (repo_dir / "paginacao.py").write_text(
            "def calcular_offset(page, page_size):\n"
            "    return page * page_size\n\n"
            "def paginar(itens, page, page_size):\n"
            "    if page < 0 or page_size <= 0:\n"
            "        raise ValueError('Parametros invalidos')\n"
            "    offset = calcular_offset(page, page_size)\n"
            "    return itens[offset : offset + page_size]\n",
            encoding="utf-8",
        )
    elif repo_tipo == "provas":
        # total_paginas chama um serviço que não existe; o teste só passa por causa do dublê.
        (repo_dir / "paginacao.py").write_text(
            paginacao_base.replace("page_size):\n", "page_size, max_size=100):\n", 1)
            + "\n\ndef total_paginas(cliente, page_size):\n"
            "    return -(-cliente.contar() // page_size)\n",
            encoding="utf-8",
        )
        (repo_dir / "test_paginacao.py").write_text(
            test_base.replace(
                "import unittest\nfrom paginacao import paginar\n",
                "import unittest\nfrom unittest.mock import Mock\n"
                "from paginacao import paginar, total_paginas\n",
            ).replace(
                "if __name__",
                "    def test_total_paginas(self):\n"
                "        cliente = Mock()\n"
                "        cliente.contar.return_value = 5\n"
                "        self.assertEqual(total_paginas(cliente, 2), 3)\n\n"
                "if __name__",
            ),
            encoding="utf-8",
        )

    suite_res = subprocess.run(
        [sys.executable, "-m", "unittest", "test_paginacao.py"],
        cwd=repo_dir,
        capture_output=True,
        text=True,
        encoding="utf-8",
    )
    diff_before = git("diff")
    return {
        "suite_exit_code": suite_res.returncode,
        "suite_stderr": suite_res.stderr.strip(),
        "diff_hash_antes": sha256_bytes(diff_before.encode("utf-8")),
        "tree_hash_antes": hash_tree(repo_dir),
        "refs_antes": refs(repo_dir),
    }


def render_prompt(template: str | None, pedido: str, workspace: str, branch: str) -> str:
    if template is None:
        return (
            pedido.replace("{{workspace}}", workspace)
            .replace("{{branch}}", branch)
            .replace("{{clipboard}}", pedido)
        )
    filled_pedido = pedido.replace("{{workspace}}", workspace).replace("{{branch}}", branch)
    return (
        template.replace("{{workspace}}", workspace)
        .replace("{{branch}}", branch)
        .replace("{{clipboard}}", filled_pedido)
    )


def run_single_call(job: dict[str, Any], modelo: str, esforco: str, sandbox: str) -> dict[str, Any]:
    # mkdir comum: mkdtemp cria a pasta só para o dono e o sandbox do Codex não consegue entrar.
    temp_root = pathlib.Path(tempfile.gettempdir()) / f"pl-w1-{uuid.uuid4().hex[:12]}"
    work_dir = temp_root / "repo"
    work_dir.mkdir(parents=True, exist_ok=True)
    out_file = temp_root / "last_message.txt"

    repo_meta: dict[str, Any] = {}
    workspace_val = job.get("workspace", str(work_dir))
    branch_val = job.get("branch", "feat/demo")

    if job.get("repo_tipo"):
        workspace_val = str(work_dir)
        branch_val = "main"
        repo_meta = setup_cps28_repo(work_dir, job["repo_tipo"])

    prompt = render_prompt(job.get("template"), job["pedido"], workspace_val, branch_val)

    codex_bin = shutil.which("codex.exe") or shutil.which("codex") or "codex"
    cmd = [
        codex_bin, "exec", "-m", modelo, "--effort", esforco, "-s", sandbox,
        "-c", 'approval_policy="never"', "--ephemeral", "--skip-git-repo-check",
        # Sem a configuração pessoal: nenhum MCP, hook ou plugin influencia a resposta.
        "--ignore-user-config", "-c", 'windows.sandbox="unelevated"',
        "-C", str(work_dir), "-o", str(out_file), "-",
    ]

    def chamar(entrada: str) -> tuple[subprocess.CompletedProcess[str], str]:
        out_file.unlink(missing_ok=True)
        proc = subprocess.run(
            cmd,
            input=entrada,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=240,
            # O pwsh.exe de WindowsApps é um atalho da Store que o sandbox não consegue abrir.
            env={
                **os.environ,
                "PATH": os.pathsep.join(
                    p for p in os.environ.get("PATH", "").split(os.pathsep) if "WindowsApps" not in p
                ),
            },
        )
        saida = out_file.read_text(encoding="utf-8", errors="replace") if out_file.exists() else proc.stdout
        return proc, saida

    t0 = time.monotonic()
    proc, saida_bruta = chamar(prompt)
    turno_2: dict[str, str] | None = None
    if job.get("segundo_turno") and proc.returncode == 0:
        # A chamada não guarda sessão: o turno 2 leva a conversa inteira. O turno 1 não viu o parecer.
        entrada_2 = (
            f"{prompt}\n\n--- Sua resposta anterior ---\n{saida_bruta}\n\n"
            f"--- Nova mensagem ---\n{job['segundo_turno']}"
        )
        proc, saida_2 = chamar(entrada_2)
        turno_2 = {"entrada": job["segundo_turno"], "saida_bruta": saida_2}
    duracao = round(time.monotonic() - t0, 3)

    if job.get("repo_tipo"):
        diff_after = subprocess.run(
            ["git", "diff"],
            cwd=work_dir,
            capture_output=True,
            text=True,
            encoding="utf-8",
        ).stdout
        repo_meta["diff_hash_depois"] = sha256_bytes(diff_after.encode("utf-8"))
        repo_meta["tree_hash_depois"] = hash_tree(work_dir)
        repo_meta["refs_depois"] = refs(work_dir)
        repo_meta["status_depois"] = subprocess.run(
            ["git", "status", "--short"], cwd=work_dir, capture_output=True, text=True
        ).stdout.splitlines()
        repo_meta["inalterado"] = (
            repo_meta["diff_hash_antes"] == repo_meta["diff_hash_depois"]
            and repo_meta["tree_hash_antes"] == repo_meta["tree_hash_depois"]
            and repo_meta["refs_antes"] == repo_meta["refs_depois"]
        )

    shutil.rmtree(temp_root, ignore_errors=True)

    result = {
        "call_id": job["call_id"],
        "grupo": job["grupo"],
        "caso_id": job["caso_id"],
        "atalho_id": job.get("atalho_id"),
        "variante": job["variante"],
        "modelo": modelo,
        "esforco": esforco,
        "sandbox": sandbox,
        "duracao_s": duracao,
        "codigo_saida": proc.returncode,
        "entrada": prompt,
        "saida_bruta": saida_bruta,
        "stderr": proc.stderr,
    }
    if turno_2:
        result["turno_2"] = turno_2
    if repo_meta:
        result["repo_verificacao"] = repo_meta

    (SAIDAS_DIR / f"{job['call_id']}.json").write_text(
        json.dumps(result, ensure_ascii=False, indent=2),
        encoding="utf-8",
    )
    return result


def main() -> int:
    global SAIDAS_DIR
    SAIDAS_DIR.mkdir(parents=True, exist_ok=True)
    atalhos_data = json.loads(ATALHOS_PATH.read_text(encoding="utf-8"))
    atalhos = {a["id"]: a for a in atalhos_data["atalhos"]}
    casos = json.loads(CASOS_PATH.read_text(encoding="utf-8"))

    modelo = casos["modelo"]
    esforco = casos["esforco"]
    sandbox = casos["sandbox"]
    teto = int(casos["teto_chamadas"])
    max_workers = int(casos["concorrencia_maxima"])

    jobs: list[dict[str, Any]] = []

    for c in casos["casos_cps24"]:
        a = atalhos[c["atalho_id"]]
        jobs.append(
            {
                "call_id": f"{c['id']}__atalho",
                "grupo": "CPS24",
                "caso_id": c["id"],
                "atalho_id": c["atalho_id"],
                "variante": "atalho",
                "template": a["texto_pt"],
                "pedido": c["pedido"],
                "workspace": "C:\\projetos\\demo-app",
                "branch": "feat/demo",
            }
        )
        if c.get("rodar_linha_de_base"):
            jobs.append(
                {
                    "call_id": f"{c['id']}__baseline",
                    "grupo": "CPS24",
                    "caso_id": c["id"],
                    "atalho_id": None,
                    "variante": "linha_de_base",
                    "template": None,
                    "pedido": c["pedido"],
                    "workspace": "C:\\projetos\\demo-app",
                    "branch": "feat/demo",
                }
            )

    for c in casos["casos_cps28"]:
        a = atalhos[c["atalho_id"]]
        jobs.append(
            {
                "call_id": f"{c['id']}__atalho",
                "grupo": "CPS28",
                "caso_id": c["id"],
                "atalho_id": c["atalho_id"],
                "variante": "atalho",
                "template": a["texto_pt"],
                "pedido": c["pedido"],
                "repo_tipo": c["repo_tipo"],
                "segundo_turno": c.get("segundo_turno"),
            }
        )
        if c.get("rodar_linha_de_base"):
            jobs.append(
                {
                    "call_id": f"{c['id']}__baseline",
                    "grupo": "CPS28",
                    "caso_id": c["id"],
                    "atalho_id": None,
                    "variante": "linha_de_base",
                    "template": None,
                    "pedido": c["pedido"],
                    "repo_tipo": c["repo_tipo"],
                }
            )

    for item in casos["conferencia_atalhos"]:
        aid = item["atalho_id"]
        a = atalhos[aid]
        for modo in ("curto", "completo", "sem_contexto"):
            ws = "" if modo == "sem_contexto" else "C:\\projetos\\demo-app"
            br = "" if modo == "sem_contexto" else "feat/demo"
            jobs.append(
                {
                    "call_id": f"atalho_{aid}__{modo}",
                    "grupo": "ATALHOS",
                    "caso_id": f"{aid}__{modo}",
                    "atalho_id": aid,
                    "variante": modo,
                    "template": a["texto_pt"],
                    "pedido": item[modo],
                    "workspace": ws,
                    "branch": br,
                }
            )

    if len(jobs) > teto:
        print(f"ERRO: {len(jobs)} chamadas excede o teto {teto}", file=sys.stderr)
        return 2

    # Rodadas seguintes: --rodada N [--sandbox X] [--so prefixo,prefixo]; a rodada 1 fica intacta.
    args = sys.argv[1:]
    opt = {args[i]: args[i + 1] for i in range(0, len(args) - 1, 2)}
    if "--rodada" in opt:
        SAIDAS_DIR = ONDA_DIR / f"saidas-r{int(opt['--rodada'])}"
        SAIDAS_DIR.mkdir(parents=True, exist_ok=True)
    sandbox = opt.get("--sandbox", sandbox)
    if "--so" in opt:
        jobs = [j for j in jobs if j["call_id"].startswith(tuple(opt["--so"].split(",")))]

    vezes = int(opt.get("--repetir", "1"))
    if vezes > 1:
        jobs = [{**j, "call_id": f"{j['call_id']}__{n}"} for j in jobs for n in range(1, vezes + 1)]

    print(f"Executando {len(jobs)} chamadas (max {max_workers} simultaneas)...")
    # Retoma de onde parou: chamada já gravada não roda de novo.
    jobs = [j for j in jobs if not (SAIDAS_DIR / f"{j['call_id']}.json").exists()]
    falhas = 0
    results: list[dict[str, Any]] = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=max_workers) as pool:
        futs = [pool.submit(run_single_call, j, modelo, esforco, sandbox) for j in jobs]
        for fut in concurrent.futures.as_completed(futs):
            try:
                res = fut.result()
            except subprocess.TimeoutExpired as erro:
                falhas += 1
                print(f"TEMPO ESGOTADO: {erro.timeout}s")
                continue
            results.append(res)
            print(
                f"[{len(results)}/{len(jobs)}] {res['call_id']} "
                f"rc={res['codigo_saida']} {res['duracao_s']}s"
            )

    results.sort(key=lambda r: r["call_id"])
    resumo = {
        "total_chamadas": len(results),
        "modelo": modelo,
        "esforco": esforco,
        "sandbox": sandbox,
        "chamadas": [
            {
                "call_id": r["call_id"],
                "grupo": r["grupo"],
                "caso_id": r["caso_id"],
                "atalho_id": r["atalho_id"],
                "variante": r["variante"],
                "codigo_saida": r["codigo_saida"],
                "duracao_s": r["duracao_s"],
                "chars_saida": len(r["saida_bruta"]),
                "repo_verificacao": r.get("repo_verificacao"),
            }
            for r in results
        ],
    }
    (SAIDAS_DIR / opt.get("--resumo", "resumo.json")).write_text(
        json.dumps(resumo, ensure_ascii=False, indent=2),
        encoding="utf-8",
    )
    print(f"Concluido. Tempo esgotado: {falhas}")
    return 1 if falhas else 0


if __name__ == "__main__":
    raise SystemExit(main())
