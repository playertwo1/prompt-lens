# QA — A4l: Retenção, favoritos e limpeza seletiva

## Testes unitários JVM (`Marco5MemoryTest`)
- `a4l_retentionExpiration_removesExpiredAndProtectsPinnedFavorites`: **PASS**
- `a4l_selectiveCleanup_byProjectAndPeriod_respectsPreviewAndConfirmation`: **PASS**

## Validações manuais em aparelho
- Configuração de limite de armazenamento e medição em disco no aparelho: **NOT_RUN**
- Retomada após interrupção de limpeza seletiva no aparelho: **NOT_RUN**
