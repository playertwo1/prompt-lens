# QA — A4d: Memória local, busca e modo privado

## Testes unitários JVM (`Marco5MemoryTest`)
- `a4d_projectIsolation_separatesEntriesByProjectIdAndNoProject`: **PASS**
- `a4d_localSearch_matchesTitleAndContentLocally`: **PASS**
- `a4d_privateMode_neverWritesToDiskAndClearsOnEnd`: **PASS**
- `a4d_secretSanitization_redactsTokensAndCredentialsBeforePersisting`: **PASS**

## Validações manuais em aparelho
- Isolamento visual entre dois projetos homônimos e duas contas na UI: **NOT_RUN**
- Sessão privada no balão após recolher, reabrir e encerrar no aparelho: **NOT_RUN**
