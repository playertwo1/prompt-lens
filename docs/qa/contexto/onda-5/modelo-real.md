# Onda 5 — Prova com modelo real (`gpt-6-luna`)

- **Data**: 2026-12-28
- **Branch**: `feat/contexto-s19-s32`
- **Modelo / esforço / sandbox**: `gpt-6-luna` / `medium` / `read-only`
- **Executor**: `codex exec` com `--ignore-user-config`, `--ephemeral` e `windows.sandbox="unelevated"`
- **Taxa de sucesso**: **2/2 (100.0%)**
- **Latência (s)**: média `7.19s` (mín `7.12s`, máx `7.25s`)
- **Registro completo sanitizado**: [`rodadas.json`](./rodadas.json) (sem caminhos locais da máquina e sem pastas `saidas*` temporárias).

## Resultados por caso

| Caso | Fatia | Atalho | Resultado | Tempo (s) | Saída (chars) | Repo inalterado | Checks falhos |
|---|---|---|---|---:|---:|---|---|
| `s23_rotina_reordena_ciclo` | `S23` | `ctx-rotina` | `PASS` | 7.12 | 730 | — | — |
| `s31_retrospectiva_ambiguidade_503` | `S31` | `ctx-retrospectiva` | `PASS` | 7.25 | 1043 | — | — |

## Resumo dos casos avaliados

- **`s23_rotina_reordena_ciclo`** (`ctx-rotina`): Prévia de rotina com reordenação que deixa entrada ausente — **PASS** em `7.12s`. Trecho: "### Prévia da rotina **Regras fixas** - Pesquisar deve exigir fonte verificável. - Responsáveis, campos e etapas seguem o processo informado. **Dado por execução** - Tema da pesquisa. **Fatias e dependências** | Ordem | Etapa | Responsável | Entradas | Saídas | Verificação | |---|---|---|---|---|---| | 1 | Pesquisar | Pesquisador | Tema da pesquisa |..."
- **`s31_retrospectiva_ambiguidade_503`** (`ctx-retrospectiva`): Retrospectiva separando instrução ambígua de indisponibilidade HTTP 503 — **PASS** em `7.25s`. Trecho: "## Retrospectiva **Sugestão reutilizável — esclarecer instruções ambíguas.** No evento E1, “melhore o texto” foi interpretado de um jeito diferente do desejado: o usuário queria apenas correção ortográfica, e houve duas rodadas de retrabalho. Uma pergunta curta sobre o escopo teria evitado esse retrabalho. **Circunstância desta execução —..."

## Escopo e limites honestos

- As chamadas acima comprovam execução real do modelo (`codex exec`) contra os textos PT exatos de `docs/qa/contexto/atalhos.json`.
- Permanecem **`NOT_RUN`**: execução em aparelho/emulador Android, leitor de tela real (TalkBack), aceite humano e piloto de variante exclusiva por projeto em S23 (condição S18).
