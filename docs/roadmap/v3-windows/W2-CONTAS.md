# W2 — Contas, consumo e roteamento

[Índice e regras comuns](../V3-WINDOWS.md) · **Futura / Aguardando conclusão das fatias ativas**

**Pré-requisito** — Liberação da V3 e CPW1 comprovado. Paridade A4b/A4c. Referências Kotlin para comparação de comportamento no diretório indicado no índice: `AccountResolution.kt`, `QuotaStore.kt`, `RoutingEngine.kt`.

## Trabalho em ordem

- [x] **W2.1** Cadastrar múltiplos perfis por provedor para CLIs já autenticadas, Codex, APIs e modelos locais. Vincular identidade verificável sem extrair tokens de CLI.

- [x] **W2.2** Exibir origem e hora de consumo, limite, renovação e reserva por janela. Simular a seleção localmente com relógio injetável. Reservar atomicamente e liberar ao cancelar antes do envio.

- [x] **W2.3** Filtrar capacidades, custo e privacidade. Mostrar prévia mascarada e destino antes de fallback entre contas ou provedores. Invalidar aceite se mudar o conteúdo.

## Testes exigidos

- **C1 · R-W2.1** Alternar duas contas do mesmo provedor e revogar uma. A outra continua disponível. CLI sem identificação segura não troca de conta.

- **C2 · R-W2.2** Com 10 disponíveis e reserva 3, custo 7 cabe e 8 não. Duas solicitações de 7 obtêm uma vaga. Saldo ausente aparece desconhecido e a simulação faz zero chamadas.

- **C3 · R-W2.3** Simular indisponibilidade antes do envio. Recusa mantém zero transmissões alternativas, aceite envia uma vez sem segredo. Timeout após efeito incerto suspende a rota.

## Tarefas existentes

- `W2.1`
- `W2.2`
- `W2.3`

## Matriz S3 — arquivos previstos e provas

| Requisito | ID de tarefa | Dependências | Caminhos de escrita | CP | Cenário | Prova por revisão | Estado |
|---|---|---|---|---|---|---|---|
| R-W2.1 | W2.1 | - | crates/promptlens-core/src/providers.rs, crates/promptlens-core/src/cli_runner.rs, crates/promptlens-platform/src/secrets.rs, crates/promptlens-app/src/views/models.rs | CPW2 | C1 | [W2.md](../../qa/windows/W2.md) (`3ebe6ba`, UI `5a2eec5`) | PASS |
| R-W2.2 | W2.2 | W2.1 | crates/promptlens-core/src/fallback.rs, crates/promptlens-app/src/state/models.rs | CPW2 | C2 | [W2.md](../../qa/windows/W2.md) (`3ebe6ba`, UI `5a2eec5`) | PASS |
| R-W2.3 | W2.3 | W2.2 | crates/promptlens-core/src/pipeline.rs, crates/promptlens-app/src/state/context_preview.rs | CPW2 | C3 | [W2.md](../../qa/windows/W2.md) (`3ebe6ba`, UI `5a2eec5`) | PASS |

## Aceite CPW2

Exigir C1–C3 reproduzidos, validação S1 antes e depois do desenho e bateria comum verde. Registrar comandos, resultados e limites em `docs/qa/windows/W2.md` na execução futura. Validar esta matriz com `python scripts/verificar_roadmap.py --matriz docs/roadmap/v3-windows/W2-CONTAS.md`. Manter pendente enquanto faltar prova obrigatória.
