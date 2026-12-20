# A4c — Roteamento e fallback: registro de evidência

Roteiro de referência: `docs/roadmap/android/A4c-ROTEAMENTO.md`. Estados: PASS, PARCIAL, FAIL, BLOCKED, NOT_RUN.

**Data**: 2026-12-18.
**Tipo de prova**: testes unitários JVM (`A4cRoutingTest` em `:app:testDebugUnitTest`) com relógio e adaptadores simulados.

## Casos de referência (CPA4c)

| Caso | Estado | Evidência |
|---|---|---|
| A com 15% e piso 15%, B com 40% → Selecionar B | PASS (simulado) | `A4cRoutingTest.case 1 - A at 15pct floor 15pct, B at 40pct selects B` |
| A com 16%, consumo projetado 2, piso 15% → Excluir A | PASS (simulado) | `A4cRoutingTest.case 2 - A at 16pct with projected cost 2 and floor 15pct excludes A` |
| A e B empatadas, B renova antes → Selecionar B | PASS (simulado) | `A4cRoutingTest.case 3 - A and B tied, B renews earlier with preferEarlierRenewal selects B` |
| A com semanal ok e janela curta esgotada → Excluir A | PASS (simulado) | `A4cRoutingTest.case 4 - A with sufficient weekly quota but exhausted short window excludes A` |
| A com saldo vencido, reserva ativa, falha na atualização → Decisão manual | PASS (simulado) | `A4cRoutingTest.case 5 - stale quota with active reserve and refresh failure requests manual decision` |
| Modelo fixo indisponível → Pausar sem substituição | PASS (simulado) | `A4cRoutingTest.case 6 - fixed model unavailable pauses without substituting` |
| Alternativa de outro provedor, usuário recusa → 0 chamadas | PASS (simulado) | `A4cRoutingTest.case 7 - cross-provider fallback requires confirmation and refusing makes zero calls` |
| Timeout após criação de PR (efeito externo) → Sem segundo envio | PASS (simulado) | `A4cRoutingTest.timeout after PR creation with external effect blocks second send` |
| Retry-After ativo e cancelamento da fila | PASS (simulado) | `A4cRoutingTest.retry-after blocks destination and cancelQueue stops fallback` |
| Validação com provedores e contas reais | NOT_RUN | Depende de integração real (A5–A7). |
