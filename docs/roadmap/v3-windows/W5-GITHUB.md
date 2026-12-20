# W5 — GitHub integrado

[Índice e regras comuns](../V3-WINDOWS.md) · **Futura / Aguardando conclusão das fatias ativas**

**Pré-requisito** — Liberação da V3 e CPW4 comprovado. Paridade A8b/A8d–A8g. Referências Kotlin para comparação de comportamento no diretório indicado no índice: `GitHubAccountStore.kt`, `GitHubPublishService.kt`, `GitHubReviewService.kt`, `GitHubReleaseService.kt`.

## Trabalho em ordem

- [x] **W5.1** Usar serviço WindowsSecretStore separado por conta GitHub. Limitar leitura a repositório, referência e caminhos escolhidos. Exibir issues e invalidar cache na troca.

- [x] **W5.2** Derivar proposta de W4. Separar autorizações para criar branch, enviar alterações e abrir PR. Proibir force-push e escrita direta na branch padrão mesmo em Avançado.

- [x] **W5.3** Revisar diff, comentários, conflitos, issues vinculadas e checks de Actions no SHA atual. Invalidar parecer ao mudar head. Preparar apenas rascunho de release com manifesto SHA-256.

## Testes exigidos

- **C1 · R-W5.1** Duas contas com repositórios privados sintéticos não compartilham respostas. Revogação impede novas leituras e nenhum token aparece em configuração ou log.

- **C2 · R-W5.2** Em servidor simulado contar uma operação por aceite. Recusar PR preserva branch sem abrir PR. Mudança de SHA, branch padrão ou push forçado gera zero escritas adicionais.

- **C3 · R-W5.3** Check pendente ou head alterado impede parecer favorável. Artefato com um byte alterado é recusado. Cenário válido gera rascunho e zero publicações.

## Tarefas existentes

- `W5.1`
- `W5.2`
- `W5.3`

## Matriz S3 — arquivos previstos e provas

| Requisito | ID de tarefa | Dependências | Caminhos de escrita | CP | Cenário | Prova por revisão | Estado |
|---|---|---|---|---|---|---|---|
| R-W5.1 | W5.1 | - | crates/promptlens-platform/src/secrets.rs, crates/promptlens-core/src/providers.rs, crates/promptlens-app/src/state/project.rs | CPW5 | C1 | [W5.md](../../qa/windows/W5.md) (`ca24909`, UI `5a2eec5`) | PASS |
| R-W5.2 | W5.2 | W5.1 | crates/promptlens-core/src/context/git.rs, crates/promptlens-app/src/state/project.rs, crates/promptlens-app/src/app/confirm_lock.rs | CPW5 | C2 | [W5.md](../../qa/windows/W5.md) (`ca24909`, UI `5a2eec5`) | PASS |
| R-W5.3 | W5.3 | W5.2 | crates/promptlens-app/src/windows/workbench.rs, crates/promptlens-app/src/backend.rs | CPW5 | C3 | [W5.md](../../qa/windows/W5.md) (`ca24909`, UI `5a2eec5`) | PASS |

## Aceite CPW5

Exigir C1–C3 reproduzidos, validação S1 antes e depois do desenho e bateria comum verde. Registrar comandos, resultados e limites em `docs/qa/windows/W5.md` na execução futura. Validar esta matriz com `python scripts/verificar_roadmap.py --matriz docs/roadmap/v3-windows/W5-GITHUB.md`. Manter pendente enquanto faltar prova obrigatória.
