# W4 — Edição segura e tarefas isoladas

[Índice e regras comuns](../V3-WINDOWS.md) · **Futura / Aguardando conclusão das fatias ativas**

**Pré-requisito** — Liberação da V3 e CPW3 comprovado. Paridade A8a/A8c. Referências Kotlin para comparação de comportamento no diretório indicado no índice: `ProjectStore.kt`, `FileProjectBackupStorage.kt`, `LocalTaskExecutor.kt`.

## Trabalho em ordem

- [x] **W4.1** Montar ProjectChangeset com raiz canônica, hashes de base, diff por arquivo e seleção parcial. Revalidar na aplicação, inclusive junctions e aliases Windows.

- [x] **W4.2** Antes de gravar, criar backup recuperável com manifesto e hashes. Substituir por arquivo, reler e comparar. Em falha oferecer restauração verificada sem sobrescrever nova edição externa.

- [x] **W4.3** Executar TaskSpec tipado em cópia descartável com executável fixo, argumentos permitidos, sem shell do modelo, rede, credenciais ou escrita no original. Limitar árvore de processos, tempo e saída. Sem isolamento demonstrado, bloquear.

## Testes exigidos

- **C1 · R-W4.1** Selecionar um de dois arquivos. Somente o escolhido muda. Edição externa ou redirecionamento para fora da raiz bloqueia antes da escrita.

- **C2 · R-W4.2** Induzir falha no segundo arquivo e reiniciar. Restaurar cópia de teste byte a byte. Backup corrompido impede restauração e preserva o original.

- **C3 · R-W4.3** Em Windows testar sucesso, erro, cancelamento, limite de 2 s e teto de 64 KiB na fixture. Confirmar zero processos residuais, zero escrita externa e uma execução por aprovação vinculada à revisão.

## Tarefas existentes

- `W4.1`
- `W4.2`
- `W4.3`

## Matriz S3 — arquivos previstos e provas

| Requisito | ID de tarefa | Dependências | Caminhos de escrita | CP | Cenário | Prova por revisão | Estado |
|---|---|---|---|---|---|---|---|
| R-W4.1 | W4.1 | - | crates/promptlens-app/src/state/project.rs, crates/promptlens-core/src/context/files.rs | CPW4 | C1 | [W4.md](../../qa/windows/W4.md) (`ca24909`, UI `5a2eec5`) | PASS |
| R-W4.2 | W4.2 | W4.1 | crates/promptlens-core/src/storage/mod.rs, crates/promptlens-app/src/backend.rs | CPW4 | C2 | [W4.md](../../qa/windows/W4.md) (`ca24909`, UI `5a2eec5`) | PASS |
| R-W4.3 | W4.3 | W4.2 | crates/promptlens-platform/src/windows/mod.rs, crates/promptlens-platform/src/traits.rs, crates/promptlens-app/src/app/confirm_lock.rs | CPW4 | C3 | [W4.md](../../qa/windows/W4.md) (`ca24909`, UI `5a2eec5`) | PASS |

## Aceite CPW4

Exigir C1–C3 reproduzidos, validação S1 antes e depois do desenho e bateria comum verde. Registrar comandos, resultados e limites em `docs/qa/windows/W4.md` na execução futura. Validar esta matriz com `python scripts/verificar_roadmap.py --matriz docs/roadmap/v3-windows/W4-PROJETOS.md`. Manter pendente enquanto faltar prova obrigatória.
