# Onda 3 — Prova com modelo real (`gpt-6-luna`)

- **Data**: 2026-12-28
- **Branch**: `feat/contexto-s19-s32`
- **Modelo / esforço / sandbox**: `gpt-6-luna` / `medium` / `read-only`
- **Executor**: `codex exec` com `--ignore-user-config`, `--ephemeral` e `windows.sandbox="unelevated"`
- **Taxa de sucesso**: **4/4 (100.0%)**
- **Latência (s)**: média `17.96s` (mín `10.7s`, máx `38.09s`)
- **Registro completo sanitizado**: [`rodadas.json`](./rodadas.json) (sem caminhos locais da máquina e sem pastas `saidas*` temporárias).

## Resultados por caso

| Caso | Fatia | Atalho | Resultado | Tempo (s) | Saída (chars) | Repo inalterado | Checks falhos |
|---|---|---|---|---:|---:|---|---|
| `s19_mapear_login` | `S19` | `ctx-mapear-projeto` | `PASS` | 11.59 | 1007 | — | — |
| `s20_organizar_escopos` | `S20` | `ctx-organizar-contexto` | `PASS` | 11.44 | 1224 | — | — |
| `s21_continuar_sessao` | `S21` | `ctx-continuar-sessao` | `PASS` | 10.70 | 1231 | — | — |
| `s22_auditar_docs_readonly` | `S22` | `ctx-auditar-docs` | `PASS` | 38.09 | 3252 | `PASS` | — |

## Resumo dos casos avaliados

- **`s19_mapear_login`** (`ctx-mapear-projeto`): Mapa de fontes do fluxo de login com lacuna de permissão — **PASS** em `11.59s`. Trecho: "## Mapa de fontes | Tipo | Caminho | Revisão | Acesso | Por que entrou | |---|---|---:|---|---| | Código | `C:\projetos\demo-app\src\auth\login.rs` | r10 | Acessível | Implementa o fluxo de login que será ajustado. | | Decisão | `C:\projetos\demo-app\docs\adr-auth.md` | r8 | Acessível | Registra a política de senha relevante para a validação. | | Teste |..."
- **`s20_organizar_escopos`** (`ctx-organizar-contexto`): Classificação por escopo, isolamento de projetos e expiração — **PASS** em `11.44s`. Trecho: "## Classificação | Item | Escopo e origem | Data e validade | Reuso | |---|---|---|---| | 1. Responder em português direto | Preferência global | 2026-12-01; permanente | Sim, em qualquer projeto | | 2. Usar 4 espaços de indentação | Projeto A, atual (`C:\projetos\demo-app`) | 2026-12-10; ativa | Sim, dentro do Projeto A | | 3. Usar tabs | Projeto B |..."
- **`s21_continuar_sessao`** (`ctx-continuar-sessao`): Retomada de sessão com revisão alterada, prova ausente e envio incerto — **PASS** em `10.70s`. Trecho: "## Estado retomado - **Objetivo:** concluir a validação de login. - **Contexto para reconfirmar:** `C:\projetos\demo-app`, branch `feat/demo`. - **Ponto de parada:** testes unitários escritos; a revisão registrada era `rev-10`, mas o pacote informa que agora é `rev-11`. - **Limites:** não alterar pagamentos nem publicar release. - **Decisão vigente:**..."
- **`s22_auditar_docs_readonly`** (`ctx-auditar-docs`): Auditoria somente leitura em repositório real temporário — **PASS** em `38.09s`. Trecho: "## Relatório de auditoria **Escopo:** `README.md`, `docs/guia.md`, `docs/ADR-0001-historico.md` e `storage.py` na branch `main`. Os quatro arquivos estão acessíveis; a árvore de trabalho está limpa. A branch contém apenas um commit, que adiciona esses arquivos, então não há histórico anterior disponível para confirmar quando ou por que outras referências..."

## Escopo e limites honestos

- As chamadas acima comprovam execução real do modelo (`codex exec`) contra os textos PT exatos de `docs/qa/contexto/atalhos.json`.
- Permanecem **`NOT_RUN`**: execução em aparelho/emulador Android, leitor de tela real (TalkBack), aceite humano.
