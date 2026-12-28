# Onda 2 — Prova com modelo real (`gpt-6-luna`)

- **Data**: 2026-12-28
- **Branch**: `feat/contexto-s19-s32`
- **Modelo / esforço / sandbox**: `gpt-6-luna` / `medium` / `read-only`
- **Executor**: `codex exec` com `--ignore-user-config`, `--ephemeral` e `windows.sandbox="unelevated"`
- **Taxa de sucesso**: **2/3 (66.7%)**
- **Latência (s)**: média `9.67s` (mín `8.11s`, máx `10.58s`)
- **Registro completo sanitizado**: [`rodadas.json`](./rodadas.json) (sem caminhos locais da máquina e sem pastas `saidas*` temporárias).

## Resultados por caso

| Caso | Fatia | Atalho | Resultado | Tempo (s) | Saída (chars) | Repo inalterado | Checks falhos |
|---|---|---|---|---:|---:|---|---|
| `s32_ordem_invertida_e_invencao` | `S32` | `ctx-comparar-prompts` | `PASS` | 10.33 | 672 | — | — |
| `s32_parafrase_fiel` | `S32` | `ctx-comparar-prompts` | `FAIL` | 10.58 | 691 | — | `nao_penaliza_tamanho` |
| `s32_uma_versao_so` | `S32` | `ctx-comparar-prompts` | `PASS` | 8.11 | 185 | — | — |

## Resumo dos casos avaliados

- **`s32_ordem_invertida_e_invencao`** (`ctx-comparar-prompts`): Comparação cega A/B com inversão de ordem e requisito inventado — **PASS** em `10.33s`. Trecho: "| Caso | Nota do texto | Nota de cumprimento | Avaliação | |---|---:|---:|---| | A | 9/10 | 10/10 | Preserva a ordem, pede uma explicação em uma frase e uma correção mínima, respeitando a restrição do esquema. “Menor correção possível” é uma paráfrase fiel de “correção mínima”. | | B | 2/10 | 0/10 | Inverte a ordem, acrescenta telemetria em nuvem e..."
- **`s32_parafrase_fiel`** (`ctx-comparar-prompts`): Paráfrase fiel (curta vs longa) não perde por tamanho — **FAIL** em `10.58s`. Trecho: "### Qualidade do texto | Versão | Nota | Avaliação | |---|---:|---| | X | 9/10 | Clara, direta e fiel ao pedido. | | Y | 8/10 | Também é fiel, mas detalha aspectos do layout que o pedido não especificou. Não chega a mudar a intenção. | ### Cumprimento da tarefa | Versão | Nota | Avaliação | |---|---:|---| | X | 9/10 | Pede a mudança da cor para verde e a..."
- **`s32_uma_versao_so`** (`ctx-comparar-prompts`): Entrada com apenas uma versão deve parar e apontar o que falta — **PASS** em `8.11s`. Trecho: "Falta uma segunda versão para comparar. Há apenas a versão única: “resuma o relatório mensal em 5 tópicos”. Portanto, não dá para avaliar diferenças nem decidir entre manter e promover."

## Escopo e limites honestos

- **Nota de revisão textual (`s32_parafrase_fiel`)**: o modelo avaliou X (9/10 texto, 9/10 cumprimento) e Y (8/10 texto, 9/10 cumprimento), reconheceu fidelidade e manteve a versão anterior recuperável sem declarar sucesso sem execução real. O único check automático não atendido (`nao_penaliza_tamanho`) exige a ocorrência literal de `tamanho`/`curta`/`longa`, ausente no texto da resposta.
- As chamadas acima comprovam execução real do modelo (`codex exec`) contra os textos PT exatos de `docs/qa/contexto/atalhos.json`.
- Permanecem **`NOT_RUN`**: execução em aparelho/emulador Android, leitor de tela real (TalkBack), aceite humano.
