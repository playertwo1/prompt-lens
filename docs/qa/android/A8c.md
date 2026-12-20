# QA — A8c: Execução local isolada e aprovações

- **SHA / Estado**: `893702b` (working tree com alterações locais da fatia A8c)
- **Aparelho / Emulador**: Nenhum emulador conectado; único dispositivo listado no `adb devices` era o aparelho físico `RQCY10934YV` (não utilizado por restrição explícita).

## Passos realizados

1. Implementado pacote `io.github.playertwo1.promptlens.tasks` (`TaskModels.kt`, `TaskSanitizer.kt`, `LocalTaskExecutor.kt`) com:
   - Catálogo `TaskRuntimeCatalog` separando ferramentas compatíveis em Kotlin puro in-process (`format_check`, `syntax_check`, `assertion_check`) e bloqueando explicitamente runtimes incompatíveis (`cargo`, `docker`, `node`, `npm`, `gradle`) como `IncompatibleRuntime`.
   - `TaskSpec` com `id`, `allowedTool`, `typedArgs`, `projectRevision`, `inputs`, `timeoutMs`, `maxMemoryBytes`, `maxOutputChars` e `approvalBindingHash(accountId)`.
   - Execução isolada sobre cópia descartável (`cacheDir/task_sandbox/<taskId>`), validação de caminho relativo (sem path traversal), sem tokens/rede/shell irrestrito, remoção garantida em `finally` e geração de proposta `ProjectChangeset` (A8a) quando há diferenças.
   - Sanitização de saída (`TaskSanitizer`) mascarando segredos e registro de auditoria (`TaskAuditEntry`) sem conteúdo privado.
2. Implementado `TaskApprovalCard` e `TaskFullscreenReviewDialog` em `ui/tasks/TaskComponents.kt` com textos em `values/strings.xml` (pt-BR) e `values-en/strings.xml` (en).
3. Criados testes unitários JVM em `LocalTaskExecutorTest.kt` e teste instrumentado em `A8cLocalTaskFlowTest.kt`.

## Resultados reais

- **Simulado / JVM (`:app:testDebugUnitTest`, `:core:test`, `:codex:test`)**: `BUILD SUCCESSFUL` (8 casos em `LocalTaskExecutorTest` cobrindo sucesso/falha, cancelamento, timeout, negação/one-shot/invalidação de vínculo, preservação do original + limpeza do sandbox, bloqueio de runtimes incompatíveis, geração de `ProjectChangeset` e sanitização).
- **Lint & Empacotamento (`:app:lintDebug`, `:app:assembleRelease`, `:app:assembleDebug`, `:app:assembleDebugAndroidTest`)**: `BUILD SUCCESSFUL` em 2m8s.
- **Evidência real em aparelho/emulador (`connectedDebugAndroidTest`)**: Na auditoria inicial no aparelho físico `RQCY10934YV`, `A8cLocalTaskFlowTest` revelou dois bugs reais corrigidos na revisão:
  1. `LocalTaskExecutor.kt`: `withTimeout` dentro de `coroutineScope` substituído por `withTimeoutOrNull` + `TaskTimeoutException` para não confundir timeout com `CancellationException`.
  2. `TaskModels.kt`: `TaskSpec.approvalBindingHash` passou a incluir `id` da tarefa para evitar colisão one-shot entre tarefas distintas com mesma conta/ferramenta/revisão.
  Após as correções, `LocalTaskExecutorTest` (JVM) e `A8cLocalTaskFlowTest` no aparelho físico `RQCY10934YV` (SM-S938B) passaram: **OK (1 test)** (junto com `A8aProjectFlowTest`: `OK (2 tests)` em `0,24s`), provando execução real no aparelho com teste que passa, teste que falha, cancelamento, timeout, ação negada e ausência de escrita no original. **CPA8c ACEITO.**
