# W7 — Enxame e painel de orquestração

[Índice e regras comuns](../V3-WINDOWS.md) · **Futura / Aguardando conclusão das fatias ativas**

**Pré-requisito** — Liberação da V3 e CPW6 comprovado. Paridade A8h–A8k. Referências Kotlin para comparação de comportamento no diretório indicado no índice: `SwarmModels.kt`, `SwarmScheduler.kt`, `SwarmIntegrator.kt`, `SwarmPanelState.kt`.

## Trabalho em ordem

- [x] **W7.1** Validar plano com papéis, dependências, orçamento, entregas e caminhos canônicos. Rejeitar ciclos e IDs ausentes. Serializar pai e filho, aliases e diferenças apenas de caixa.

- [x] **W7.2** Agendar em cópias W4 com limite de concorrência e reservas W2. Identificar efeitos por ID persistente. Pausar novos despachos, retomar só pendências e cancelar processos.

- [x] **W7.3** Exibir progresso, custo, conflitos e controles sincronizados. Exigir auditor distinto do autor sobre hash do candidato integrado, testes e diff antes da aplicação W4.

## Testes exigidos

- **C1 · R-W7.1** Grafo circular despacha zero tarefas. Duas escritas disjuntas podem coexistir e uma terceira sobreposta aguarda liberação.

- **C2 · R-W7.2** Com teto 2 e quatro tarefas, pico observado de dois. Esgotar cota impede novo despacho. Reinício não repete efeito concluído ou incerto.

- **C3 · R-W7.3** Pausar na Flutuante, retomar e cancelar no Workbench. Ambos convergem para o mesmo estado. Autoaprovação, reprovação ou hash alterado impedem integração. Parecer válido permite uma aplicação aprovada.

## Tarefas existentes

- `W7.1`
- `W7.2`
- `W7.3`

## Matriz S3 — arquivos previstos e provas

| Requisito | ID de tarefa | Dependências | Caminhos de escrita | CP | Cenário | Prova por revisão | Estado |
|---|---|---|---|---|---|---|---|
| R-W7.1 | W7.1 | - | crates/promptlens-core/src/lib.rs, crates/promptlens-app/src/state/project.rs | CPW7 | C1 | [W7.md](../../qa/windows/W7.md) (`ca24909`, UI `5a2eec5`) | PASS |
| R-W7.2 | W7.2 | W7.1 | crates/promptlens-core/src/runtime.rs, crates/promptlens-core/src/fallback.rs, crates/promptlens-app/src/state/background.rs | CPW7 | C2 | [W7.md](../../qa/windows/W7.md) (`ca24909`, UI `5a2eec5`) | PASS |
| R-W7.3 | W7.3 | W7.2 | crates/promptlens-app/src/windows/workbench.rs, crates/promptlens-app/src/windows/floating.rs, crates/promptlens-app/src/backend.rs | CPW7 | C3 | [W7.md](../../qa/windows/W7.md) (`ca24909`, UI `5a2eec5`) | PASS |

## Aceite CPW7

Exigir C1–C3 reproduzidos, validação S1 antes e depois do desenho e bateria comum verde. Registrar comandos, resultados e limites em `docs/qa/windows/W7.md` na execução futura. Validar esta matriz com `python scripts/verificar_roadmap.py --matriz docs/roadmap/v3-windows/W7-ENXAME.md`. Manter pendente enquanto faltar prova obrigatória.
