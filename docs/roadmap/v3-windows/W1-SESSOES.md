# W1 — Sessões e autonomia

[Índice e regras comuns](../V3-WINDOWS.md) · **Futura / Aguardando conclusão das fatias ativas**

**Pré-requisito** — Liberação da V3 e baseline P0–P5/S5 preservada. Paridade A4/A4a. Referências Kotlin para comparação de comportamento no diretório indicado no índice: `SessionStore.kt`, `EffectBarrier.kt`, `AutonomyPolicy.kt`.

## Trabalho em ordem

- [x] **W1.1** Compartilhar sessão por projeto, conta e ID entre as duas janelas. Numerar turnos, cancelar o fluxo e descartar eventos de revisão antiga.

- [x] **W1.2** Separar histórico volátil do persistente opt-in por projeto. Antecipar o bloqueio de gravação privada de W3 e separar do histórico de melhorias.

- [x] **W1.3** Centralizar a barreira. Supervisionado confirma toda ferramenta, Moderado automatiza leituras autorizadas, Avançado admite tarefas reversíveis permitidas. Escrita, envio externo e execução sempre exigem aceite único sobre conta, sessão, revisão, destino e bytes exatos.

## Testes exigidos

- **C1 · R-W1.1** Após dois turnos alternando janelas, cancelar o terceiro e injetar resposta tardia. Restam duas respostas e zero duplicatas.

- **C2 · R-W1.2** Reabrir duas sessões sintéticas após reinício. Só a persistente retorna e outro projeto lê zero turnos.

- **C3 · R-W1.3** Testar os três modos. Dois cliques concorrentes produzem um efeito. Troca de um byte, revogação ou recusa produz zero. Resultado incerto não admite repetição automática.

## Tarefas existentes

- `W1.1`
- `W1.2`
- `W1.3`

## Matriz S3 — arquivos previstos e provas

| Requisito | ID de tarefa | Dependências | Caminhos de escrita | CP | Cenário | Prova por revisão | Estado |
|---|---|---|---|---|---|---|---|
| R-W1.1 | W1.1 | - | crates/promptlens-core/src/stream.rs, crates/promptlens-app/src/state/types.rs, crates/promptlens-app/src/windows/workbench.rs, crates/promptlens-app/src/windows/floating.rs | CPW1 | C1 | [W1.md](../../qa/windows/W1.md) (`3ebe6ba`, UI `5a2eec5`) | PASS |
| R-W1.2 | W1.2 | W1.1 | crates/promptlens-core/src/storage/history.rs, crates/promptlens-app/src/backend.rs | CPW1 | C2 | [W1.md](../../qa/windows/W1.md) (`3ebe6ba`, UI `5a2eec5`) | PASS |
| R-W1.3 | W1.3 | W1.2 | crates/promptlens-core/src/lib.rs, crates/promptlens-app/src/app/confirm_lock.rs | CPW1 | C3 | [W1.md](../../qa/windows/W1.md) (`3ebe6ba`, UI `5a2eec5`) | PASS |

## Aceite CPW1

Exigir C1–C3 reproduzidos, validação S1 antes e depois do desenho e bateria comum verde. Registrar comandos, resultados e limites em `docs/qa/windows/W1.md` na execução futura. Validar esta matriz com `python scripts/verificar_roadmap.py --matriz docs/roadmap/v3-windows/W1-SESSOES.md`. Manter pendente enquanto faltar prova obrigatória.
