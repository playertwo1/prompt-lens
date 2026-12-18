# QA A8i — Paralelismo, cotas e recuperação

- **Status geral:** `PASS` (validação JVM automatizada) / `NOT_RUN` (validação manual em aparelho)
- **Implementação:**
  - `android/app/src/main/java/io/github/playertwo1/promptlens/swarm/SwarmScheduler.kt`
- **Cobertura verificada (`PASS`):**
  - Execução paralela de fatias com dependências satisfeitas e caminhos de escrita disjuntos
  - Respeito a `maxConcurrency` e `SwarmQuotaGate` (`Marco8SwarmAndA9Test.A8i executes disjoint slices in parallel and respects quota`)
  - Idempotência de eventos e prevenção de repetição de efeitos externos já confirmados
- **Validações manuais (`NOT_RUN`):**
  - Teste de perda de rede real e encerramento de processo em aparelho.
