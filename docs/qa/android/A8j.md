# QA A8j — Isolamento, integração e auditoria independente

- **Status geral:** `PASS` (validação JVM automatizada) / `NOT_RUN` (validação manual em aparelho)
- **Implementação:**
  - `android/app/src/main/java/io/github/playertwo1/promptlens/swarm/SwarmIntegrator.kt`
- **Cobertura verificada (`PASS`):**
  - Rejeição de escrita fora do escopo declarado (`SwarmMergeResult.RejectedOutOfScope`)
  - Detecção de conflito entre fatias antes de mesclar (`SwarmMergeResult.ConflictDetected`)
  - Exigência de `AuditVerdict.APPROVED` antes de promover changeset (`Marco8SwarmAndA9Test.A8j rejects out of scope writes and requires independent audit approval`)
- **Validações manuais (`NOT_RUN`):**
  - Auditoria independente com sessão real de provedor no aparelho.
