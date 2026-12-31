# C2 — Evidências Android (`:core`: C2.1, C2.3, C2.4, C2.5 + CPC2)

- **Branch:** `feat/c2-comandos`
- **Worktree:** `C:\Users\notefael\.t3\scratch\wt-promptlens-c2`
- **Módulo alterado:** `android/core` (`Command.kt`, `Prompts.kt`, `Fidelity.kt` e `CommandResolutionC2Test.kt`)
- **Escopo estrito respeitado:** Nenhum arquivo em `crates/`, `android/app/` ou `docs/roadmap/` foi modificado; nenhum `git commit` ou `git push` foi executado.

---

## Separação de estados

| Categoria | Estado | Evidência / Motivo |
|---|---|---|
| **Prova local** | **PASS** | `Set-Location C:\Users\notefael\.t3\scratch\wt-promptlens-c2\android; .\gradlew.bat :core:test` → `Command exited with code 0`, `BUILD SUCCESSFUL in 1m 50s` (`6 actionable tasks: 4 executed, 2 up-to-date`). Todos os testes unitários do módulo `:core` passaram, incluindo `FixtureRunnerTest`, `FidelityTest` e os novos testes de `CommandResolutionC2Test`. |
| **Execução no destino** | **NOT_RUN** | Emulador/dispositivo Android não iniciado nesta fatia; trabalho restrito ao módulo `:core` (lógica pura Kotlin/JVM). |
| **Aceite humano** | **NOT_RUN** | Depende de revisão funcional/visual após integração das fatias C2 e execução em dispositivo/emulador. |

---

## C2.2 no Android — `N/A`

Conforme registrado em [`docs/qa/composicao/C0/android-baseline.md`](../C0/android-baseline.md) (seção C0.5), o item **C2.2** (indexação de `SKILL.md` em subpastas de filesystem local/monorepo, múltiplas raízes e projetos aninhados) é **`N/A` no Android**, porque o cliente mobile opera sob sandbox sem acesso arbitrário a diretórios locais de repositórios. Skills entram exclusivamente por `BuiltInSkills` ou importação explícita via Storage Access Framework (`OpenDocument`).

---

## Alterações realizadas (ownership `:core`)

1. **[`Command.kt`](../../../../android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/Command.kt)** — C2.1, C2.3 e C2.4:
   - Adicionados `CommandResolutionStatus`, `CommandCandidate` e `LeadCommandResolution` (`Resolved`, `Collision`, `Unknown`).
   - Adicionado `resolveLeadCommand` (sobrecarga com `List<CommandCandidate>` e conveniência com `List<String>` anotada com `@JvmName("resolveLeadCommandTriggers")`):
     1. Comandos embutidos (`/swarm`, `/boost`, `/teamwork`).
     2. Correspondência exata antes de aliases (`EXACT`).
     3. Alias único dentro do tipo/prefixo com normalização `- _ :` ↔ `.` (`UNIQUE_ALIAS`).
     4. Em colisão (mais de um candidato concorrente), retorna `LeadCommandResolution.Collision` expondo **todos os candidatos e suas origens**, sem desempate silencioso.
     5. Sem lista lida (`listRead == false`), `/` aceita namespaces conhecidos ou `ns:nome` que não pareçam arquivos (`NAMESPACED`).
   - `splitLeadCommand` delega para `resolveLeadCommand` e retorna `null` em colisão (nunca seleciona silenciosamente um corpo ambíguo).
   - Adicionado `isValidSkillReference` para distinguir `$skill` (padrão `^[a-z][a-z0-9-]*$`) de variáveis de ambiente como `$HOME`.
   - Adicionado `extractCommandArguments` para preservar aspas (`"..."` / `'...'`), ordem e valores literais de argumentos após o comando.
   - Adicionado `switchSwarmCommandPrefix` para troca explícita entre `/swarm`, `/boost` e `/teamwork` preservando argumentos entre aspas e texto livre editável.

2. **[`Prompts.kt`](../../../../android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/Prompts.kt)** — C2.3:
   - Adicionada função pura `argumentPreservationGuidance(command: String)` instruindo a preservação de argumentos declarados, aspas (arquivos com espaços), ordem e valores literais durante geração, refinamento e continuação, tratando `argument-hint` apenas como ajuda visual e proibindo execução do comando.
   - `commandGuidance` permaneceu byte a byte alinhado com `crates/promptlens-core/src/prompts/mod.rs` para não quebrar a fixture compartilhada `prompts/casos/comando-conhecido` em `FixtureRunnerTest`.

3. **[`BasePrompt.kt`](../../../../android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/BasePrompt.kt)** — Paridade com `base.txt` / `prompts.json`:
   - Mantido **sem alteração** (byte a byte idêntico à fixture `prompts/base` gerada a partir de `crates/promptlens-core/src/prompts/base.txt`). Uma tentativa inicial de alterar uma linha no bullet `- Keep every concrete detail...` foi detectada por `FixtureRunnerTest > prompts/base` e revertida para preservar paridade até que `base.txt` e `prompts.json` sejam atualizados em conjunto na integração pelo coordenador.

4. **[`Fidelity.kt`](../../../../android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/Fidelity.kt)** — C2.5:
   - Adicionados `PreservationKind`, `PreservationFinding` e `checkPreservation(original, improved)` com detecção determinística de:
     - perda de aspas em argumentos de comando com espaços (`QUOTED_ARG`);
     - alteração de ordem de argumentos declarados (`ARG_ORDER`);
     - perda de marcadores de ordem/dependência (`DEPENDENCY_ORDER`), exceção (`EXCEPTION`) e autorização prévia (`PRIOR_APPROVAL`) ao encurtar pedidos condicionados (PT/EN).
   - Pedidos curtos simples de uma linha sem marcadores condicionais retornam lista vazia (sem falsos positivos).
   - `checkFidelity` foi preservado intacto para manter 100% de paridade com `docs/qa/refinamento/fidelidade-casos.json`.

5. **[`CommandResolutionC2Test.kt`](../../../../android/core/src/test/kotlin/io/github/playertwo1/promptlens/core/CommandResolutionC2Test.kt)** — Testes unitários C2.1, C2.3, C2.4 e C2.5:
   - `exactMatchTakesPrecedenceOverNormalizedAlias`
   - `frontendPolishResolvesToUniqueAliasFrontendColonPolish`
   - `twoCompetingAliasesReturnCollisionWithOriginsAndNoSilentTieBreak`
   - `isolatedUnknownAndDollarSkillCases`
   - `atPrefixNeverCollidesWithSlashCommand`
   - `quotedArgumentsOrderAndValuesArePreserved`
   - `switchSwarmCommandPrefixPreservesQuotedArgsAndEditableText`
   - `argumentPreservationGuidanceProtectsArgumentsAndQuotes`
   - `checkPreservationDetectsLostQuotesAndReorderedArgs`
   - `checkPreservationProtectsConditionalOrderExceptionAndApproval`
   - `checkPreservationDoesNotPenalizeShortOneLineRequests`

---

## Nota para integração (Coordenador)

- Para embutir `argumentPreservationGuidance` diretamente em `commandGuidance` / `base.txt`, atualizar em conjunto `crates/promptlens-core/src/prompts/base.txt`, `crates/promptlens-core/src/prompts/mod.rs`, `android/core/.../BasePrompt.kt`, `android/core/.../Prompts.kt` e regenerar a fixture compartilhada `prompts.json`.

---

## Comando de verificação

```powershell
Set-Location C:\Users\notefael\.t3\scratch\wt-promptlens-c2\android; .\gradlew.bat :core:test
```

Resultado final:
- `Command exited with code 0`
- `BUILD SUCCESSFUL in 1m 50s`
- `6 actionable tasks: 4 executed, 2 up-to-date`
