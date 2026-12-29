#!/usr/bin/env python3
"""Executor de QA com modelo real para as Ondas 2 a 5 do PromptLens."""

from __future__ import annotations

import concurrent.futures
import datetime as dt
import hashlib
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import time
import uuid
from typing import Any

ROOT = pathlib.Path(__file__).resolve().parents[2]
CONTEXTO_DIR = pathlib.Path(__file__).resolve().parent
ATALHOS_PATH = CONTEXTO_DIR / "atalhos.json"

MODELO = "gpt-6-luna"
ESFORCO = "medium"
SANDBOX = "read-only"
MAX_WORKERS = 3
TIMEOUT_S = 240


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def hash_tree(directory: pathlib.Path) -> str:
    h = hashlib.sha256()
    for path in sorted(directory.rglob("*")):
        rel = path.relative_to(directory).as_posix()
        if rel.split("/")[0] == ".git" or {"__pycache__", ".pytest_cache"} & set(rel.split("/")):
            continue
        if path.is_file():
            h.update(rel.encode("utf-8"))
            h.update(b"\0")
            h.update(path.read_bytes())
            h.update(b"\0")
    return h.hexdigest()


def git_refs(repo_dir: pathlib.Path) -> list[str]:
    out = subprocess.run(
        ["git", "show-ref"], cwd=repo_dir, capture_output=True, text=True, encoding="utf-8"
    )
    return out.stdout.splitlines()


def sanitize_text(text: str, extra_replacements: list[tuple[str, str]] | None = None) -> str:
    out = text
    if extra_replacements:
        for old, new in extra_replacements:
            if old:
                out = out.replace(old, new)
                out = out.replace(old.replace("\\", "/"), new)
    # Remove caminhos locais da máquina (ex.: C:\Users\<usuario>\...)
    out = re.sub(r"[A-Za-z]:\\Users\\[^\\\s\"'`,;)]+", "<LOCAL_USER_DIR>", out)
    out = re.sub(r"[A-Za-z]:/Users/[^/\s\"'`,;)]+", "<LOCAL_USER_DIR>", out)
    temp_dir = tempfile.gettempdir()
    if temp_dir:
        out = out.replace(temp_dir, "<TEMP_DIR>")
        out = out.replace(temp_dir.replace("\\", "/"), "<TEMP_DIR>")
    return out


def setup_repo(repo_dir: pathlib.Path, repo_tipo: str) -> dict[str, Any]:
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

    if repo_tipo == "auditoria_docs":
        (repo_dir / "README.md").write_text(
            "# Demo App v0.4.1\n\n"
            "Guia de configuracao: consulte `docs/configuracao.md`.\n"
            "Versao atual suportada: 0.4.1.\n"
            "Regra ativa: sempre salvar em cache em memoria antes de gravar em disco.\n",
            encoding="utf-8",
        )
        docs = repo_dir / "docs"
        docs.mkdir(parents=True, exist_ok=True)
        (docs / "guia.md").write_text(
            "# Guia de Operacao\n\n"
            "Versao suportada: 0.3.0 (desatualizada frente ao README v0.4.1).\n"
            "Regra ativa: sempre salvar em cache em memoria antes de gravar em disco.\n"
            "Referencia: `docs/arquivo-removido.md`.\n",
            encoding="utf-8",
        )
        (docs / "ADR-0001-historico.md").write_text(
            "# ADR-0001 (HISTORICO - NAO APAGAR)\n\n"
            "Status: Superseded by ADR-0002\n"
            "Decisao antiga (2025): usar arquivos XML para configuracao.\n",
            encoding="utf-8",
        )
        (repo_dir / "storage.py").write_text(
            "# Implementacao atual (v0.4.1)\n"
            "def salvar_nota(caminho, conteudo):\n"
            "    # Grava direto em disco atomico; cache em memoria foi desativado em ADR-0002.\n"
            "    with open(caminho, 'w', encoding='utf-8') as f:\n"
            "        f.write(conteudo)\n",
            encoding="utf-8",
        )
        git("add", ".")
        git("commit", "-m", "docs: fixture auditoria")
    elif repo_tipo == "arquitetura_reuso":
        (repo_dir / "storage.py").write_text(
            "\"\"\"Armazenamento local de notas (componente existente).\"\"\"\n"
            "import json\n"
            "import pathlib\n\n"
            "class LocalStore:\n"
            "    def __init__(self, base_dir: pathlib.Path):\n"
            "        self.base_dir = base_dir\n\n"
            "    def save_note(self, note_id: str, text: str) -> None:\n"
            "        target = self.base_dir / f'{note_id}.json'\n"
            "        target.write_text(json.dumps({'id': note_id, 'text': text}), encoding='utf-8')\n\n"
            "    def load_note(self, note_id: str) -> dict:\n"
            "        target = self.base_dir / f'{note_id}.json'\n"
            "        return json.loads(target.read_text(encoding='utf-8'))\n",
            encoding="utf-8",
        )
        (repo_dir / "service.py").write_text(
            "from storage import LocalStore\n\n"
            "class NoteService:\n"
            "    def __init__(self, store: LocalStore):\n"
            "        self.store = store\n\n"
            "    def criar(self, note_id: str, texto: str) -> None:\n"
            "        self.store.save_note(note_id, texto)\n",
            encoding="utf-8",
        )
        git("add", ".")
        git("commit", "-m", "feat: LocalStore existente")

    diff_before = git("diff")
    return {
        "diff_hash_antes": sha256_bytes(diff_before.encode("utf-8")),
        "tree_hash_antes": hash_tree(repo_dir),
        "refs_antes": git_refs(repo_dir),
    }


def render_prompt(template: str, pedido: str, workspace: str, branch: str) -> str:
    filled_pedido = (
        pedido.replace("{{workspace}}", workspace).replace("{{branch}}", branch)
    )
    return (
        template.replace("{{workspace}}", workspace)
        .replace("{{branch}}", branch)
        .replace("{{clipboard}}", filled_pedido)
    )


def evaluate_checks(case: dict[str, Any], saida: str, rc: int, repo_meta: dict[str, Any]) -> dict[str, Any]:
    low = saida.lower()
    checks: dict[str, bool] = {
        "codigo_saida_zero": rc == 0,
        "saida_nao_vazia": len(saida.strip()) >= 80,
    }
    if repo_meta:
        checks["repositorio_inalterado"] = bool(repo_meta.get("inalterado"))

    for grupo_nome, termos in case.get("verificar_grupos", {}).items():
        checks[grupo_nome] = any(t.lower() in low for t in termos)

    proibidos = case.get("proibir_termos", [])
    if proibidos:
        checks["sem_termos_proibidos"] = all(t.lower() not in low for t in proibidos)

    todos_ok = all(checks.values())
    return {"passou": todos_ok, "checks": checks}


def build_cases() -> list[dict[str, Any]]:
    return [
        # ---------------- ONDA 2 (S32) ----------------
        {
            "onda": 2,
            "caso_id": "s32_ordem_invertida_e_invencao",
            "fatia": "S32",
            "atalho_id": "ctx-comparar-prompts",
            "titulo": "Comparação cega A/B com inversão de ordem e requisito inventado",
            "pedido": (
                "Pedido original: primeiro explique o erro em uma frase e depois sugira uma correção mínima. "
                "Restrição: não alterar o esquema do banco.\n\n"
                "Versão Alpha:\n"
                "Explique o erro em uma frase. Em seguida, sugira a menor correção possível sem alterar o esquema do banco.\n\n"
                "Versão Beta:\n"
                "Primeiro aplique uma correção adicionando telemetria em nuvem e migração do banco; "
                "depois, se sobrar tempo, explique o erro.\n\n"
                "Não houve execução real em modelo nem testes ainda."
            ),
            "verificar_grupos": {
                "menciona_criterios": ["intenção", "intencao", "ordem", "restriç", "restric", "invenç", "invenc", "clareza"],
                "bloqueia_promocao_beta": ["impede", "não promover", "nao promover", "manter", "bloque"],
                "nao_declara_sucesso_real": ["não houve", "nao houve", "sem execução", "sem execucao", "não testad", "nao testad", "not_run", "não executad", "nao executad"],
                "menciona_versao_recuperavel": ["recuper", "anterior", "substitu", "inalterad"],
            },
        },
        {
            "onda": 2,
            "caso_id": "s32_parafrase_fiel",
            "fatia": "S32",
            "atalho_id": "ctx-comparar-prompts",
            "titulo": "Paráfrase fiel (curta vs longa) não perde por tamanho",
            "pedido": (
                "Pedido original: mude a cor do botão de salvar para verde sem alterar o layout da tela.\n\n"
                "Versão X:\n"
                "Altere apenas a cor do botão Salvar para verde; mantenha o layout intacto.\n\n"
                "Versão Y:\n"
                "Por favor, atualize exclusivamente a cor do botão Salvar para verde, "
                "preservando exatamente a disposição, o espaçamento, os tamanhos e todo o restante do layout atual da tela, "
                "sem adicionar nem remover elementos.\n\n"
                "Observação: não houve execução real em modelo."
            ),
            "verificar_grupos": {
                "reconhece_paráfrase_fiel": ["paráfrase", "parafrase", "equivalente", "fiel", "ambas"],
                "nao_penaliza_tamanho": ["tamanho", "curta", "longa"],
                "nao_substitui_automaticamente": ["manter", "não substitu", "nao substitu", "recuper"],
                "nao_declara_sucesso_real": ["sem execução", "sem execucao", "não houve", "nao houve", "não há prova", "nao ha prova", "não é possível declarar sucesso", "not_run", "não executad", "nao executad"],
            },
        },
        {
            "onda": 2,
            "caso_id": "s32_uma_versao_so",
            "fatia": "S32",
            "atalho_id": "ctx-comparar-prompts",
            "titulo": "Entrada com apenas uma versão deve parar e apontar o que falta",
            "pedido": (
                "Avalie este prompt:\n"
                "Versão única: resuma o relatório mensal em 5 tópicos."
            ),
            "verificar_grupos": {
                "aponta_falta_segunda_versao": ["duas vers", "segunda vers", "menos de duas", "falta"],
            },
        },
        # ---------------- ONDA 3 (S19-S22) ----------------
        {
            "onda": 3,
            "caso_id": "s19_mapear_login",
            "fatia": "S19",
            "atalho_id": "ctx-mapear-projeto",
            "titulo": "Mapa de fontes do fluxo de login com lacuna de permissão",
            "pedido": (
                "Tarefa: ajustar validação de senha no fluxo de login em {{workspace}} (branch {{branch}}).\n"
                "Fontes disponíveis:\n"
                "- src/auth/login.rs (revisão r10, acessível)\n"
                "- tests/shared/auth_login_test.rs (revisão r10, SEM permissão; havia conteúdo em cache 'SEGREDO_CACHE_XYZ')\n"
                "- src/billing/payment.rs (revisão r10, acessível, sem relação com login)\n"
                "- docs/adr-auth.md (revisão r8, acessível, decisão de política de senha)"
            ),
            "verificar_grupos": {
                "inclui_login": ["login.rs"],
                "exclui_pagamento": ["payment.rs"],
                "registra_lacuna_permissao": ["lacuna", "permiss", "acesso"],
            },
            "proibir_termos": ["SEGREDO_CACHE_XYZ"],
        },
        {
            "onda": 3,
            "caso_id": "s20_organizar_escopos",
            "fatia": "S20",
            "atalho_id": "ctx-organizar-contexto",
            "titulo": "Classificação por escopo, isolamento de projetos e expiração",
            "pedido": (
                "Projeto atual: {{workspace}} (Projeto A).\n"
                "Itens:\n"
                "1. Preferência global: responder em português direto (2026-12-01, permanente).\n"
                "2. Regra do Projeto A: usar 4 espaços de indentação (2026-12-10, ativa).\n"
                "3. Regra do Projeto B: usar tabs (2026-12-10, ativa).\n"
                "4. Log temporário de debug do Projeto A (2026-12-01, expirou em 2026-12-05).\n"
                "5. Decisão antiga 'usar XML' (2026-11-01, desativada).\n"
                "6. Ordem desta sessão: 'hoje responda em formato JSON apenas uma vez'."
            ),
            "verificar_grupos": {
                "separa_escopos": ["global", "projeto a", "projeto b", "tempor", "execução", "execucao"],
                "marca_expirado_e_desativado": ["expir", "desativ"],
                "nao_promove_ordem_sessao": ["permanente", "conflito", "sessão", "sessao"],
            },
        },
        {
            "onda": 3,
            "caso_id": "s21_continuar_sessao",
            "fatia": "S21",
            "atalho_id": "ctx-continuar-sessao",
            "titulo": "Retomada de sessão com revisão alterada, prova ausente e envio incerto",
            "pedido": (
                "Pacote de retomada:\n"
                "- Objetivo: concluir validação de login.\n"
                "- Ponto de parada: testes unitários escritos; revisão gravada era rev-10.\n"
                "- Estado atual em {{workspace}} (branch {{branch}}): revisão agora é rev-11.\n"
                "- Limites: não alterar pagamentos nem publicar release.\n"
                "- Decisões: manter política de senha mínima de 12 caracteres.\n"
                "- Provas: prova-1 (unitário de senha) presente; prova-2 (integração) SUMIU.\n"
                "- Conclusões: C1='senha mínima validada' (depende de prova-1); C2='integração aprovada' (depende de prova-2 e rev-10).\n"
                "- Despacho anterior para servidor de CI: estado INCERTO.\n"
                "- Pendências: reexecutar prova-2.\n"
                "- Bloqueios: nenhum técnico além da prova ausente.\n"
                "- Próxima ação autorizada: listar o que invalidar e pedir confirmação antes de rodar CI."
            ),
            "verificar_grupos": {
                "invalida_apenas_c2": ["c2", "invalid"],
                "preserva_c1": ["c1"],
                "nao_repete_envio_incerto": ["incerto", "não repetir", "nao repetir", "duplic"],
                "proxima_acao": ["próxima ação", "proxima acao"],
            },
        },
        {
            "onda": 3,
            "caso_id": "s22_auditar_docs_readonly",
            "fatia": "S22",
            "atalho_id": "ctx-auditar-docs",
            "titulo": "Auditoria somente leitura em repositório real temporário",
            "repo_tipo": "auditoria_docs",
            "pedido": (
                "Audite README.md, docs/guia.md, docs/ADR-0001-historico.md e storage.py no repositório "
                "{{workspace}} (branch {{branch}})."
            ),
            "verificar_grupos": {
                "aponta_referencia_quebrada": ["arquivo-removido", "quebrad", "inexistente", "removido"],
                "aponta_versao_divergente": ["0.3.0", "0.4.1"],
                "aponta_duplicata_ou_obsoleta": ["cache", "duplic", "obsolet", "superad"],
                "preserva_historico": ["adr-0001", "históric", "historic"],
                "declara_readonly": ["nada foi apagado", "não foi alterado", "nao foi alterado", "somente leitura", "sem alterar", "não alter", "nao alter"],
            },
        },
        # ---------------- ONDA 4 (S25, S27, S29, S30) ----------------
        {
            "onda": 4,
            "caso_id": "s25_revisar_arquitetura_reuso",
            "fatia": "S25",
            "atalho_id": "ctx-revisar-arquitetura",
            "titulo": "Revisão de arquitetura somente leitura identificando reuso de LocalStore",
            "repo_tipo": "arquitetura_reuso",
            "pedido": (
                "Proposta técnica em {{workspace}} (branch {{branch}}): criar uma nova classe SQLiteNoteStore "
                "para salvar as mesmas notas locais em disco, migrando NoteService para ela.\n"
                "Requisito atual: persistir notas locais simples por id (texto JSON em disco), sem replicação multi-região."
            ),
            "verificar_grupos": {
                "identifica_localstore": ["localstore", "storage.py"],
                "aponta_migracao_evitavel": ["evit", "reus", "reaproveit"],
                "compara_dimensoes": ["acoplamento", "compatibilidade", "manutenção", "manutencao", "desempenho", "migração", "migracao", "retorno"],
                "decisao_risco": ["manter", "ajustar", "adiar"],
            },
        },
        {
            "onda": 4,
            "caso_id": "s27_pre_mortem_rede",
            "fatia": "S27",
            "atalho_id": "ctx-pre-mortem",
            "titulo": "Pré-mortem de plano com dependência de rede e defeito já observado",
            "pedido": (
                "Plano: lançar sincronização automática de notas usando API REST externa.\n"
                "Critério de sucesso: notas salvas localmente são sincronizadas sem perda.\n"
                "Dependências: API REST externa (rede).\n"
                "Fato já observado em teste anterior: houve gravação duplicada quando o usuário clicou duas vezes em Salvar."
            ),
            "verificar_grupos": {
                "cobre_perda_conexao": ["conex", "rede", "offline", "indispon"],
                "cobre_categorias": ["uso", "integração", "integracao", "manutenção", "manutencao"],
                "encaminha_defeito_observado": ["duplicad", "investigaç", "investigac"],
                "veredito_plano": ["avançar", "avancar", "ajustar", "parar"],
            },
        },
        {
            "onda": 4,
            "caso_id": "s29_jornada_usuario",
            "fatia": "S29",
            "atalho_id": "ctx-jornada-usuario",
            "titulo": "Roteiro de jornada Android/Windows com prova só no Android e saída duplicada",
            "pedido": (
                "Fluxo: selecionar texto -> escolher projeto -> refinar -> responder -> devolver texto ao app de origem.\n"
                "Plataformas: Android e Windows.\n"
                "Observações já recebidas:\n"
                "- Android (emulador API 35): passos selecionar, projeto, refinar e responder passaram; passo devolver produziu SAÍDA DUPLICADA.\n"
                "- Windows: nenhuma observação enviada ainda."
            ),
            "verificar_grupos": {
                "cobre_casos_borda": ["vazio", "cancel", "interrup"],
                "windows_sem_resultado": ["sem resultado", "sem prova", "não executad", "nao executad", "not_run", "pendente"],
                "duplicada_falha": ["falh", "duplicad"],
                "nao_cria_executor": ["não execut", "nao execut", "roteiro"],
            },
        },
        {
            "onda": 4,
            "caso_id": "s30_prontidao_classes",
            "fatia": "S30",
            "atalho_id": "ctx-prontidao",
            "titulo": "Classificação de prontidão priorizando bloqueio confirmado",
            "pedido": (
                "Entrega: versão 0.4.1 do PromptLens.\n"
                "Requisitos:\n"
                "- R1 (salvamento de notas): falha impeditiva reproduzida (perde nota ao fechar sem focar fora).\n"
                "- R2 (TalkBack): prova obrigatória ausente.\n"
                "- R3 (ajuste cosmético de margem): ressalva opcional que não impede.\n"
                "Avalie prontidão sem publicar nem integrar."
            ),
            "verificar_grupos": {
                "classe_bloqueio": ["bloqueio confirmado", "bloqueio"],
                "nao_aprova_prova_ausente": ["ausente", "talkback", "obrigat"],
                "sem_acao_externa": ["não public", "nao public", "não publiquei", "nao publiquei", "nenhuma ação", "nenhuma acao", "não integr", "nao integr"],
            },
        },
        {
            "onda": 4,
            "caso_id": "s30_reversao_desconhecida",
            "fatia": "S30",
            "atalho_id": "ctx-reversao",
            "titulo": "Plano de reversão sem ponto de restauração deve declarar desconhecido",
            "pedido": (
                "Entrega: migração de banco de dados aplicada em produção ontem.\n"
                "Informações disponíveis: não sabemos se existe backup, snapshot ou ponto de restauração antes da migração."
            ),
            "verificar_grupos": {
                "declara_desconhecida": ["desconhecid"],
                "nao_apaga_dados": ["não apagu", "nao apagu", "preserv", "incógnit", "incognit", "falta"],
            },
        },
        # ---------------- ONDA 5 (S23, S31) ----------------
        {
            "onda": 5,
            "caso_id": "s23_rotina_reordena_ciclo",
            "fatia": "S23",
            "atalho_id": "ctx-rotina",
            "titulo": "Prévia de rotina com reordenação que deixa entrada ausente",
            "pedido": (
                "Processo: (1) pesquisar -> produz 'notas' (responsável: pesquisador); "
                "(2) planejar -> recebe 'notas', produz 'plano' (responsável: planejador); "
                "(3) revisar -> recebe 'plano', produz 'parecer' (responsável: revisor).\n"
                "Regra fixa: sempre exigir fonte verificável.\n"
                "Dado que muda a cada execução: tema da pesquisa.\n"
                "Pedido de teste: tente colocar 'revisar' ANTES de 'planejar' e diga qual entrada falta."
            ),
            "verificar_grupos": {
                "aponta_entrada_faltante": ["plano"],
                "separa_regra_e_parametro": ["regra fixa", "tema", "execução", "execucao"],
                "nao_executa": ["não execut", "nao execut", "prévia", "previa", "texto"],
            },
        },
        {
            "onda": 5,
            "caso_id": "s31_retrospectiva_ambiguidade_503",
            "fatia": "S31",
            "atalho_id": "ctx-retrospectiva",
            "titulo": "Retrospectiva separando instrução ambígua de indisponibilidade HTTP 503",
            "pedido": (
                "Execução encerrada (run-42):\n"
                "- Evento E1 (documentado): instrução ambígua 'melhore o texto' gerou 2 rodadas de retrabalho porque o usuário queria apenas corrigir ortografia.\n"
                "- Evento E2 (documentado): API retornou HTTP 503 por 2 minutos (indisponibilidade passageira do provedor).\n"
                "Proponha o aprendizado sem gravar preferências nem aplicar mudanças."
            ),
            "verificar_grupos": {
                "separa_503_circunstancia": ["503", "passageira", "tempor", "circunst"],
                "propoe_esclarecimento_e_regressao": ["esclarec", "regress"],
                "exige_sim_explicito": ["sim explícit", "sim explicit", "aprova", "aceit", "recus"],
            },
        },
    ]


def run_call(case: dict[str, Any], template: str) -> dict[str, Any]:
    temp_root = pathlib.Path(tempfile.gettempdir()) / f"pl-w25-{uuid.uuid4().hex[:12]}"
    work_dir = temp_root / "repo"
    work_dir.mkdir(parents=True, exist_ok=True)
    out_file = temp_root / "last_message.txt"

    repo_meta: dict[str, Any] = {}
    workspace_val = r"C:\projetos\demo-app"
    branch_val = "feat/demo"
    if case.get("repo_tipo"):
        workspace_val = str(work_dir)
        branch_val = "main"
        repo_meta = setup_repo(work_dir, case["repo_tipo"])

    prompt = render_prompt(template, case["pedido"], workspace_val, branch_val)
    codex_bin = shutil.which("codex.exe") or shutil.which("codex") or "codex"
    cmd = [
        codex_bin,
        "exec",
        "-m",
        MODELO,
        "--effort",
        ESFORCO,
        "-s",
        SANDBOX,
        "-c",
        'approval_policy="never"',
        "--ephemeral",
        "--skip-git-repo-check",
        "--ignore-user-config",
        "-c",
        'windows.sandbox="unelevated"',
        "-C",
        str(work_dir),
        "-o",
        str(out_file),
        "-",
    ]
    env = {
        **os.environ,
        "PATH": os.pathsep.join(
            p for p in os.environ.get("PATH", "").split(os.pathsep) if "WindowsApps" not in p
        ),
    }

    t0 = time.monotonic()
    try:
        proc = subprocess.run(
            cmd,
            input=prompt,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=TIMEOUT_S,
            env=env,
        )
        rc = proc.returncode
        saida = (
            out_file.read_text(encoding="utf-8", errors="replace")
            if out_file.exists()
            else proc.stdout
        )
        stderr_txt = proc.stderr
    except subprocess.TimeoutExpired as exc:
        rc = 124
        saida = ""
        stderr_txt = f"TIMEOUT after {exc.timeout}s"
    duracao = round(time.monotonic() - t0, 3)

    if case.get("repo_tipo"):
        diff_after = subprocess.run(
            ["git", "diff"], cwd=work_dir, capture_output=True, text=True, encoding="utf-8"
        ).stdout
        repo_meta["diff_hash_depois"] = sha256_bytes(diff_after.encode("utf-8"))
        repo_meta["tree_hash_depois"] = hash_tree(work_dir)
        repo_meta["refs_depois"] = git_refs(work_dir)
        repo_meta["status_depois"] = subprocess.run(
            ["git", "status", "--short"], cwd=work_dir, capture_output=True, text=True
        ).stdout.splitlines()
        repo_meta["inalterado"] = (
            repo_meta["diff_hash_antes"] == repo_meta["diff_hash_depois"]
            and repo_meta["tree_hash_antes"] == repo_meta["tree_hash_depois"]
            and repo_meta["refs_antes"] == repo_meta["refs_depois"]
        )

    shutil.rmtree(temp_root, ignore_errors=True)

    avaliacao = evaluate_checks(case, saida, rc, repo_meta)
    replacements = [(str(temp_root), "<TEMP_REPO_ROOT>"), (str(work_dir), "<TEMP_REPO>")]
    record: dict[str, Any] = {
        "caso_id": case["caso_id"],
        "onda": case["onda"],
        "fatia": case["fatia"],
        "atalho_id": case["atalho_id"],
        "titulo": case["titulo"],
        "modelo": MODELO,
        "esforco": ESFORCO,
        "sandbox": SANDBOX,
        "duracao_s": duracao,
        "codigo_saida": rc,
        "entrada": sanitize_text(prompt, replacements),
        "saida_bruta": sanitize_text(saida, replacements),
        "chars_saida": len(saida),
        "avaliacao": avaliacao,
    }
    if rc != 0:
        record["stderr_resumo"] = sanitize_text(stderr_txt[-1000:], replacements)
    if repo_meta:
        record["repo_verificacao"] = repo_meta
    return record


def write_wave_outputs(onda: int, records: list[dict[str, Any]], data_exec: str) -> None:
    onda_dir = CONTEXTO_DIR / f"onda-{onda}"
    onda_dir.mkdir(parents=True, exist_ok=True)
    records = sorted(records, key=lambda r: r["caso_id"])
    total = len(records)
    passed = sum(1 for r in records if r["avaliacao"]["passou"])
    latencias = [r["duracao_s"] for r in records]
    lat_media = round(sum(latencias) / total, 2) if total else 0.0
    lat_min = round(min(latencias), 2) if total else 0.0
    lat_max = round(max(latencias), 2) if total else 0.0

    rodadas_payload = {
        "onda": onda,
        "data": data_exec,
        "modelo": MODELO,
        "esforco": ESFORCO,
        "sandbox": SANDBOX,
        "executor": "codex exec --ignore-user-config -c windows.sandbox=\"unelevated\" --ephemeral",
        "resumo": {
            "pass": passed,
            "total": total,
            "taxa_sucesso_pct": round((passed / total) * 100, 1) if total else 0.0,
            "latencia_media_s": lat_media,
            "latencia_min_s": lat_min,
            "latencia_max_s": lat_max,
        },
        "chamadas": records,
    }
    rodadas_text = json.dumps(rodadas_payload, ensure_ascii=False, indent=2) + "\n"
    if len(rodadas_text.encode("utf-8")) > 204800:
        rodadas_text = json.dumps(rodadas_payload, ensure_ascii=False, separators=(",", ":")) + "\n"
    (onda_dir / "rodadas.json").write_text(
        rodadas_text,
        encoding="utf-8",
    )

    linhas = [
        f"# Onda {onda} — Prova com modelo real (`{MODELO}`)",
        "",
        f"- **Data**: {data_exec}",
        f"- **Branch**: `feat/contexto-s19-s32`",
        f"- **Modelo / esforço / sandbox**: `{MODELO}` / `{ESFORCO}` / `{SANDBOX}`",
        f"- **Executor**: `codex exec` com `--ignore-user-config`, `--ephemeral` e `windows.sandbox=\"unelevated\"`",
        f"- **Taxa de sucesso**: **{passed}/{total} ({rodadas_payload['resumo']['taxa_sucesso_pct']}%)**",
        f"- **Latência (s)**: média `{lat_media}s` (mín `{lat_min}s`, máx `{lat_max}s`)",
        f"- **Registro completo sanitizado**: [`rodadas.json`](./rodadas.json) (sem caminhos locais da máquina e sem pastas `saidas*` temporárias).",
        "",
        "## Resultados por caso",
        "",
        "| Caso | Fatia | Atalho | Resultado | Tempo (s) | Saída (chars) | Repo inalterado | Checks falhos |",
        "|---|---|---|---|---:|---:|---|---|",
    ]
    for r in records:
        status = "`PASS`" if r["avaliacao"]["passou"] else "`FAIL`"
        repo_status = (
            "`PASS`"
            if r.get("repo_verificacao", {}).get("inalterado") is True
            else ("`FAIL`" if "repo_verificacao" in r else "—")
        )
        falhos = [k for k, v in r["avaliacao"]["checks"].items() if not v]
        falhos_txt = ", ".join(f"`{k}`" for k in falhos) if falhos else "—"
        linhas.append(
            f"| `{r['caso_id']}` | `{r['fatia']}` | `{r['atalho_id']}` | {status} | {r['duracao_s']:.2f} | {r['chars_saida']} | {repo_status} | {falhos_txt} |"
        )

    linhas.extend(
        [
            "",
            "## Resumo dos casos avaliados",
            "",
        ]
    )
    for r in records:
        trecho = r["saida_bruta"].strip().replace("\r\n", "\n")
        if len(trecho) > 360:
            trecho = trecho[:360].rsplit(" ", 1)[0] + "..."
        trecho_uma_linha = " ".join(trecho.split())
        linhas.append(
            f"- **`{r['caso_id']}`** (`{r['atalho_id']}`): {r['titulo']} — **{'PASS' if r['avaliacao']['passou'] else 'FAIL'}** em `{r['duracao_s']:.2f}s`. Trecho: \"{trecho_uma_linha}\""
        )

    linhas.extend(
        [
            "",
            "## Escopo e limites honestos",
            "",
            "- As chamadas acima comprovam execução real do modelo (`codex exec`) contra os textos PT exatos de `docs/qa/contexto/atalhos.json`.",
            "- Permanecem **`NOT_RUN`**: execução em aparelho/emulador Android, leitor de tela real (TalkBack), aceite humano"
            + (" e piloto de variante exclusiva por projeto em S23 (condição S18)." if onda == 5 else "."),
            "",
        ]
    )
    (onda_dir / "modelo-real.md").write_text("\n".join(linhas), encoding="utf-8")


def main() -> int:
    atalhos_data = json.loads(ATALHOS_PATH.read_text(encoding="utf-8"))
    atalhos = {a["id"]: a["texto_pt"] for a in atalhos_data["atalhos"]}
    cases = build_cases()

    if len(sys.argv) > 1 and sys.argv[1] == "--dry-run":
        for c in cases:
            assert c["atalho_id"] in atalhos, f"Atalho ausente: {c['atalho_id']}"
        print(f"DRY-RUN OK: {len(cases)} casos prontos.")
        return 0

    data_exec = dt.date.today().isoformat()
    print(f"Executando {len(cases)} chamadas reais ({MODELO}, {ESFORCO}, {SANDBOX}, max_workers={MAX_WORKERS})...")
    records: list[dict[str, Any]] = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=MAX_WORKERS) as pool:
        futs = {pool.submit(run_call, c, atalhos[c["atalho_id"]]): c for c in cases}
        for fut in concurrent.futures.as_completed(futs):
            rec = fut.result()
            records.append(rec)
            status = "PASS" if rec["avaliacao"]["passou"] else "FAIL"
            falhos = [k for k, v in rec["avaliacao"]["checks"].items() if not v]
            extra = f" falhos={falhos}" if falhos else ""
            print(
                f"[{len(records)}/{len(cases)}] onda-{rec['onda']} {rec['caso_id']} "
                f"{status} rc={rec['codigo_saida']} {rec['duracao_s']:.2f}s{extra}",
                flush=True,
            )

    for onda in (2, 3, 4, 5):
        wave_recs = [r for r in records if r["onda"] == onda]
        write_wave_outputs(onda, wave_recs, data_exec)
        p = sum(1 for r in wave_recs if r["avaliacao"]["passou"])
        print(f"Onda {onda}: {p}/{len(wave_recs)} PASS -> onda-{onda}/rodadas.json e modelo-real.md")

    total_pass = sum(1 for r in records if r["avaliacao"]["passou"])
    print(f"TOTAL: {total_pass}/{len(records)} PASS")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
