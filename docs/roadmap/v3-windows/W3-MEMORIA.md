# W3 — Memória, retenção e continuidade

[Índice e regras comuns](../V3-WINDOWS.md) · **Futura / Aguardando conclusão das fatias ativas**

**Pré-requisito** — Liberação da V3 e CPW2 comprovado. Paridade A4d/A4l/A4e. Referências Kotlin para comparação de comportamento no diretório indicado no índice: `LocalMemoryStore.kt`, `SecretSanitizer.kt`, `HandoffSummaryBuilder.kt`.

## Trabalho em ordem

- [x] **W3.1** Evoluir SQLite via rusqlite em transação versionada. Reutilizar canonical_project_key e separar conversas W1 por projeto. Indexar busca local e favoritos.

- [x] **W3.2** Definir retenção por categoria, prévia da limpeza seletiva e proteção de favoritos. Modo Privado só em RAM, sem índice, exportação, log de conteúdo ou restauração.

- [x] **W3.3** Resumir localmente objetivo, decisões, pendências e arquivos autorizados. Editar e revisar o resumo sanitizado antes da transferência por W2.

## Testes exigidos

- **C1 · R-W3.1** Migrar duas vezes uma cópia com histórico V1. Contagens permanecem iguais e consulta por termo comum retorna só o projeto ativo. Erro induzido faz rollback.

- **C2 · R-W3.2** Avançar relógio além da validade. Remover uma entrada expirada e manter favorita e projeto vizinho. Cancelar limpeza não altera linhas. Marcador privado ausente no banco, WAL e logs após fechar.

- **C3 · R-W3.3** Injetar chave falsa e fonte excluída. Ambas ausentes na prévia e no envio. Alterar destinatário exige novo aceite. Recusa transmite zero bytes.

## Tarefas existentes

- `W3.1`
- `W3.2`
- `W3.3`

## Matriz S3 — arquivos previstos e provas

| Requisito | ID de tarefa | Dependências | Caminhos de escrita | CP | Cenário | Prova por revisão | Estado |
|---|---|---|---|---|---|---|---|
| R-W3.1 | W3.1 | - | crates/promptlens-core/src/storage/mod.rs, crates/promptlens-core/src/storage/history.rs, crates/promptlens-app/src/backend.rs | CPW3 | C1 | [W3.md](../../qa/windows/W3.md) (`ca24909`, UI `5a2eec5`) | PASS |
| R-W3.2 | W3.2 | W3.1 | crates/promptlens-app/src/state/history_clear.rs, crates/promptlens-app/src/views/history.rs, crates/promptlens-core/src/storage/history.rs | CPW3 | C2 | [W3.md](../../qa/windows/W3.md) (`ca24909`, UI `5a2eec5`) | PASS |
| R-W3.3 | W3.3 | W3.2 | crates/promptlens-core/src/context/secrets.rs, crates/promptlens-app/src/state/context_preview.rs | CPW3 | C3 | [W3.md](../../qa/windows/W3.md) (`ca24909`, UI `5a2eec5`) | PASS |

## Aceite CPW3

Exigir C1–C3 reproduzidos, validação S1 antes e depois do desenho e bateria comum verde. Registrar comandos, resultados e limites em `docs/qa/windows/W3.md` na execução futura. Validar esta matriz com `python scripts/verificar_roadmap.py --matriz docs/roadmap/v3-windows/W3-MEMORIA.md`. Manter pendente enquanto faltar prova obrigatória.
