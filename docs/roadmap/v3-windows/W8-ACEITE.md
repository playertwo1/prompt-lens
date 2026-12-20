# W8 — Aceite final Windows

[Índice e regras comuns](../V3-WINDOWS.md) · **Futura / Aguardando conclusão das fatias ativas**

**Pré-requisito** — Liberação da V3 e CPW7 comprovado. Paridade A9 e P0–P5, S5. Referências Kotlin para comparação de comportamento no diretório indicado no índice: `SessionStore.kt`, `SwarmIntegrator.kt`.

## Trabalho em ordem

- [x] **W8.1** Congelar fixtures e baseline V1 no mesmo host. Comparar Flutuante, Workbench, Mini, temas, foco, bandeja, paste-back, oito slots, Append e cinco níveis de contexto. Exercitar .specify/feature.json válido, ausente e externo.

- [x] **W8.2** Percorrer W1–W7 em projeto descartável da conversa ao resumo, ferramenta, proposta, auditoria e PR simulado. Repetir offline, com credencial revogada, cancelamento e reinício.

- [x] **W8.3** Executar a bateria completa do índice, build release e empacotamento local. Testar inicialização do pacote em perfil limpo, recuperação do histórico e integridade do manifesto. Não publicar.

## Testes exigidos

- **C1 · R-W8.1** Comparar capturas e payloads sanitizados. Zero perda de atalhos ou fontes autorizadas e zero conteúdo da funcionalidade errada. Medir RAM em bandeja abaixo de 40 MB e abertura por Ctrl+Shift+Space abaixo de 150 ms.

- **C2 · R-W8.2** Caminho autorizado produz uma proposta auditada. Recusa e repetição produzem zero efeitos adicionais. Confirmar ausência de segredos em logs e artefatos. Separar ensaio real autorizado de mocks.

- **C3 · R-W8.3** Recalcular SHA-256 de EXE e ZIP e comparar com SHA256SUMS.txt. Exigir sete checkpoints anteriores comprovados, zero regressões abertas e relatório por ambiente. Falha de hash impede aceite.

## Tarefas existentes

- `W8.1`
- `W8.2`
- `W8.3`

## Matriz S3 — arquivos previstos e provas

| Requisito | ID de tarefa | Dependências | Caminhos de escrita | CP | Cenário | Prova por revisão | Estado |
|---|---|---|---|---|---|---|---|
| R-W8.1 | W8.1 | - | crates/promptlens-app/src/app/tests.rs, crates/promptlens-app/src/state/tests.rs, crates/promptlens-core/src/context/tests.rs | CPW8 | C1 | [W8.md](../../qa/windows/W8.md) (`5a2eec5`) | PASS |
| R-W8.2 | W8.2 | W8.1 | crates/promptlens-app/src/views/shared/tests.rs, crates/promptlens-app/src/state/tests.rs | CPW8 | C2 | [W8.md](../../qa/windows/W8.md) (`5a2eec5`) | PASS |
| R-W8.3 | W8.3 | W8.2 | docs/qa/windows/W8.md | CPW8 | C3 | [W8.md](../../qa/windows/W8.md) (`5a2eec5`) | PASS |

## Aceite CPW8

Exigir C1–C3 reproduzidos, validação S1 antes e depois do desenho e bateria comum verde. Registrar comandos, resultados e limites em `docs/qa/windows/W8.md` na execução futura. Validar esta matriz com `python scripts/verificar_roadmap.py --matriz docs/roadmap/v3-windows/W8-ACEITE.md`. Manter pendente enquanto faltar prova obrigatória.
